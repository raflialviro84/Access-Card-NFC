use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use crate::core::chip::identify_card_family;
use crate::core::hce::{ApduLogEntry, HceEmulatorSession};
use crate::core::hex_util::bytes_to_spaced_hex;
use crate::core::mifare::{MifareClassicDump, MifareSectorDump};
use crate::core::ndef::NdefRecordData;
use crate::core::vault::{
    load_vault_from_dir, now_unix_secs, save_vault_to_dir, AccessCardProfile, CardCategory,
    VaultData,
};

#[derive(Debug, Clone)]
pub struct HardwareCapabilities {
    pub nfc_supported: bool,
    pub nfc_enabled: bool,
    pub hce_supported: bool,
    pub is_desktop_simulator: bool,
}

impl Default for HardwareCapabilities {
    fn default() -> Self {
        Self {
            nfc_supported: false,
            nfc_enabled: false,
            hce_supported: false,
            is_desktop_simulator: !cfg!(target_os = "android"),
        }
    }
}

#[derive(Debug, Clone)]
pub enum NfcOperationMode {
    IdleHce,
    ScanningOriginal {
        custom_keys: Vec<[u8; 6]>,
        progress_note: String,
    },
    WritingBackup {
        source_card: AccessCardProfile,
        write_cuid_block0: bool,
        allow_same_uid_overwrite: bool,
        progress_note: String,
    },
}

#[derive(Debug, Clone)]
pub enum WorkbenchOutcome {
    None,
    ScanSuccess(AccessCardProfile),
    WriteSuccess {
        target_uid: Vec<u8>,
        summary: String,
    },
    Error {
        title: String,
        detail: String,
        recovery_hint: String,
    },
}

pub struct SharedNfcRuntime {
    pub storage_dir: PathBuf,
    pub vault: VaultData,
    pub vault_load_error: Option<String>,
    pub capabilities: HardwareCapabilities,
    pub mode: NfcOperationMode,
    pub last_outcome: WorkbenchOutcome,
    pub hce_session: HceEmulatorSession,
    pub apdu_logs: Vec<ApduLogEntry>,
    pub repaint_hook: Option<Box<dyn Fn() + Send + Sync>>,
}

static RUNTIME: OnceLock<Mutex<SharedNfcRuntime>> = OnceLock::new();

pub fn global_runtime() -> &'static Mutex<SharedNfcRuntime> {
    RUNTIME.get_or_init(|| {
        let default_dir = std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("kuncinfc_data");
        let (vault, vault_load_error) = match load_vault_from_dir(&default_dir) {
            Ok(v) => (v, None),
            Err(e) => (VaultData::default(), Some(e)),
        };
        Mutex::new(SharedNfcRuntime {
            storage_dir: default_dir,
            vault,
            vault_load_error,
            capabilities: HardwareCapabilities::default(),
            mode: NfcOperationMode::IdleHce,
            last_outcome: WorkbenchOutcome::None,
            hce_session: HceEmulatorSession::default(),
            apdu_logs: Vec::new(),
            repaint_hook: None,
        })
    })
}

pub fn init_runtime_storage(dir: PathBuf, caps: HardwareCapabilities) {
    if let Ok(mut rt) = global_runtime().lock() {
        rt.storage_dir = dir.clone();
        rt.capabilities = caps;
        match load_vault_from_dir(&dir) {
            Ok(v) => {
                rt.vault = v;
                rt.vault_load_error = None;
            }
            Err(e) => {
                rt.vault_load_error = Some(e);
            }
        }
        rt.notify_ui();
    }
}

impl SharedNfcRuntime {
    pub fn persist_vault(&mut self) -> Result<(), String> {
        let res = save_vault_to_dir(&self.storage_dir, &self.vault);
        if res.is_ok() {
            self.vault_load_error = None;
        }
        res
    }

    pub fn set_mode(&mut self, new_mode: NfcOperationMode) {
        let poll_reader = !matches!(new_mode, NfcOperationMode::IdleHce);
        self.mode = new_mode;
        #[cfg(target_os = "android")]
        crate::jni_bridge::request_android_nfc_mode(poll_reader);
        #[cfg(not(target_os = "android"))]
        let _ = poll_reader;
        self.notify_ui();
    }

    pub fn notify_ui(&self) {
        if let Some(hook) = &self.repaint_hook {
            hook();
        }
    }

    pub fn handle_incoming_apdu(&mut self, command: &[u8]) -> Vec<u8> {
        // Reload vault if empty in case HostApduService started while UI process was cold.
        if self.vault.cards.is_empty() {
            if let Ok(disk_vault) = load_vault_from_dir(&self.storage_dir) {
                self.vault = disk_vault;
            }
        }

        let Some(active) = self.vault.active_card().cloned() else {
            let sw = vec![0x6A, 0x82];
            self.push_apdu_log(
                "Tidak ada kartu aktif",
                command,
                &sw,
                "Ditolak karena belum ada kartu aktif di Dompet Kartu",
            );
            return sw;
        };

        let (resp, summary) = self.hce_session.process_apdu(
            command,
            &active.uid,
            &active.ndef_records,
            active.custom_hce_aid.as_deref(),
            &active.custom_apdu_rules,
        );

        let card_id = active.id.clone();
        if let Some(c) = self.vault.cards.iter_mut().find(|c| c.id == card_id) {
            c.last_used_unix_secs = Some(now_unix_secs());
        }
        self.push_apdu_log(&active.name, command, &resp, &summary);
        self.notify_ui();
        resp
    }

    pub fn handle_hce_deactivated(&mut self, reason: i32) {
        self.hce_session.reset();
        let note = if reason == 0 {
            "Pembaca selesai berkomunikasi (tautan RF terputus normal)"
        } else {
            "Layanan HCE dipilih ulang oleh AID lain"
        };
        self.apdu_logs.insert(
            0,
            ApduLogEntry {
                timestamp_unix_secs: now_unix_secs(),
                card_name: self
                    .vault
                    .active_card()
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| String::from("-")),
                command_hex: String::from("[DEACTIVATED]"),
                response_hex: String::from("-"),
                summary: String::from(note),
            },
        );
        if self.apdu_logs.len() > 80 {
            self.apdu_logs.truncate(80);
        }
        self.notify_ui();
    }

    fn push_apdu_log(&mut self, card_name: &str, cmd: &[u8], resp: &[u8], summary: &str) {
        self.apdu_logs.insert(
            0,
            ApduLogEntry {
                timestamp_unix_secs: now_unix_secs(),
                card_name: String::from(card_name),
                command_hex: bytes_to_spaced_hex(cmd, " "),
                response_hex: bytes_to_spaced_hex(resp, " "),
                summary: String::from(summary),
            },
        );
        if self.apdu_logs.len() > 80 {
            self.apdu_logs.truncate(80);
        }
    }

    // Desktop-only test harness for exercising scan, write, error, and HCE states without spoofing real phone data.
    pub fn simulate_desktop_scan(&mut self, preset: DesktopSimPreset) {
        match preset {
            DesktopSimPreset::ApartmentClassic1K => {
                let uid = vec![0x04, 0xA2, 0x9C, 0x11];
                let mut b0 = [0u8; 16];
                b0[0..4].copy_from_slice(&uid);
                b0[4] = 0x04 ^ 0xA2 ^ 0x9C ^ 0x11;
                b0[5] = 0x08;
                b0[6] = 0x04;
                b0[7] = 0x00;

                let mut data_block = [0u8; 16];
                data_block[0..12].copy_from_slice(b"APT-TWR-B12A");

                let mut trailer = [0xFFu8; 16];
                trailer[6] = 0xFF;
                trailer[7] = 0x07;
                trailer[8] = 0x80;
                trailer[9] = 0x69;

                let mut sectors = Vec::with_capacity(16);
                for s in 0..16u8 {
                    let blocks = if s == 0 {
                        vec![b0, data_block, [0u8; 16], trailer]
                    } else {
                        vec![[0u8; 16], [0u8; 16], [0u8; 16], trailer]
                    };
                    sectors.push(MifareSectorDump {
                        sector_index: s,
                        authenticated: true,
                        key_a: Some([0xFF; 6]),
                        key_b: Some([0xFF; 6]),
                        blocks,
                    });
                }

                let techs = vec![
                    String::from("android.nfc.tech.NfcA"),
                    String::from("android.nfc.tech.MifareClassic"),
                ];
                let family = identify_card_family(4, Some([0x04, 0x00]), Some(0x08), &techs, 0);
                let profile = AccessCardProfile {
                    id: String::new(),
                    name: String::from("Kartu Apartemen (Simulasi)"),
                    category: CardCategory::Apartemen,
                    location_note: String::from("Pintu Lobi & Lift"),
                    uid,
                    atqa: Some([0x04, 0x00]),
                    sak: Some(0x08),
                    techs,
                    family,
                    ndef_records: Vec::new(),
                    mifare_classic: Some(MifareClassicDump {
                        size_bytes: 1024,
                        sectors,
                    }),
                    ultralight: None,
                    iso_dep: None,
                    custom_hce_aid: None,
                    custom_apdu_rules: Vec::new(),
                    saved_at_unix_secs: now_unix_secs(),
                    last_used_unix_secs: None,
                };
                self.last_outcome = WorkbenchOutcome::ScanSuccess(profile);
                self.mode = NfcOperationMode::IdleHce;
            }
            DesktopSimPreset::GateIsoDepNdef => {
                let uid = vec![0x08, 0x4F, 0x21, 0x7E];
                let techs = vec![
                    String::from("android.nfc.tech.NfcA"),
                    String::from("android.nfc.tech.IsoDep"),
                    String::from("android.nfc.tech.Ndef"),
                ];
                let family = identify_card_family(4, Some([0x04, 0x00]), Some(0x20), &techs, 0);
                let profile = AccessCardProfile {
                    id: String::new(),
                    name: String::from("Gerbang Cluster (Simulasi)"),
                    category: CardCategory::GerbangPerumahan,
                    location_note: String::from("Palang Masuk Utama"),
                    uid,
                    atqa: Some([0x04, 0x00]),
                    sak: Some(0x20),
                    techs,
                    family,
                    ndef_records: vec![NdefRecordData::new_text("id", "GATE-RESIDENT-0192")],
                    mifare_classic: None,
                    ultralight: None,
                    iso_dep: Some(crate::core::vault::IsoDepInfo {
                        historical_bytes: vec![0x80, 0x31, 0x80, 0x65],
                        hi_layer_response: Vec::new(),
                    }),
                    custom_hce_aid: Some(crate::core::hce::KUNCINFC_CUSTOM_AID.to_vec()),
                    custom_apdu_rules: Vec::new(),
                    saved_at_unix_secs: now_unix_secs(),
                    last_used_unix_secs: None,
                };
                self.last_outcome = WorkbenchOutcome::ScanSuccess(profile);
                self.mode = NfcOperationMode::IdleHce;
            }
            DesktopSimPreset::TagLostError => {
                self.last_outcome = WorkbenchOutcome::Error {
                    title: String::from("Kartu Terlepas Sebelum Pembacaan Selesai"),
                    detail: String::from(
                        "Koneksi RF terputus pada sektor 4 (TagLostException).",
                    ),
                    recovery_hint: String::from(
                        "Tempelkan kartu tepat pada kumparan NFC belakang ponsel dan tahan diam selama 2 detik.",
                    ),
                };
                self.mode = NfcOperationMode::IdleHce;
            }
            DesktopSimPreset::BlankCardWriteSuccess => {
                if let NfcOperationMode::WritingBackup {
                    source_card,
                    write_cuid_block0,
                    ..
                } = &self.mode
                {
                    let target_uid = if *write_cuid_block0 {
                        source_card.uid.clone()
                    } else {
                        vec![0x14, 0xE0, 0x55, 0x09]
                    };
                    let summary = format!(
                        "Berhasil menyalin profil '{}' ke kartu cadangan (Blok 0 CUID: {}).",
                        source_card.name,
                        if *write_cuid_block0 {
                            "Ditulis dengan checksum BCC valid"
                        } else {
                            "Dilewati"
                        }
                    );
                    self.last_outcome = WorkbenchOutcome::WriteSuccess {
                        target_uid,
                        summary,
                    };
                    self.mode = NfcOperationMode::IdleHce;
                }
            }
        }
        self.notify_ui();
    }
}

#[derive(Debug, Clone, Copy)]
pub enum DesktopSimPreset {
    ApartmentClassic1K,
    GateIsoDepNdef,
    TagLostError,
    BlankCardWriteSuccess,
}
