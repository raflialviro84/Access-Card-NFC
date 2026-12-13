use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::core::chip::{
    analyze_emulation_capability, identify_card_family, CardFamily, EmulationCapability,
};
use crate::core::hce::CustomApduRule;
use crate::core::mifare::{MifareClassicDump, UltralightDump};
use crate::core::ndef::NdefRecordData;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardCategory {
    Apartemen,
    GerbangPerumahan,
    Kantor,
    Lainnya,
}

impl CardCategory {
    pub const ALL: [CardCategory; 4] = [
        Self::Apartemen,
        Self::GerbangPerumahan,
        Self::Kantor,
        Self::Lainnya,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::Apartemen => "Apartemen",
            Self::GerbangPerumahan => "Gerbang Perumahan",
            Self::Kantor => "Kantor",
            Self::Lainnya => "Lainnya",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemePreference {
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IsoDepInfo {
    pub historical_bytes: Vec<u8>,
    pub hi_layer_response: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessCardProfile {
    pub id: String,
    pub name: String,
    pub category: CardCategory,
    pub location_note: String,
    pub uid: Vec<u8>,
    pub atqa: Option<[u8; 2]>,
    pub sak: Option<u8>,
    pub techs: Vec<String>,
    pub family: CardFamily,
    pub ndef_records: Vec<NdefRecordData>,
    pub mifare_classic: Option<MifareClassicDump>,
    pub ultralight: Option<UltralightDump>,
    pub iso_dep: Option<IsoDepInfo>,
    pub custom_hce_aid: Option<Vec<u8>>,
    pub custom_apdu_rules: Vec<CustomApduRule>,
    pub saved_at_unix_secs: u64,
    pub last_used_unix_secs: Option<u64>,
}

impl AccessCardProfile {
    pub fn emulation_capability(&self) -> EmulationCapability {
        analyze_emulation_capability(
            self.family,
            !self.ndef_records.is_empty(),
            self.custom_hce_aid.as_ref().is_some_and(|a| !a.is_empty())
                || !self.custom_apdu_rules.is_empty(),
        )
    }

    pub fn recompute_family(&mut self) {
        let ul_pages = self
            .ultralight
            .as_ref()
            .map(|u| u.pages.len())
            .unwrap_or(0);
        self.family = identify_card_family(
            self.uid.len(),
            self.atqa,
            self.sak,
            &self.techs,
            ul_pages,
        );
    }

    pub fn memory_summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some(mc) = &self.mifare_classic {
            parts.push(format!(
                "{}/{} sektor Classic terbaca",
                mc.readable_sector_count(),
                mc.sectors.len()
            ));
        }
        if let Some(ul) = &self.ultralight {
            parts.push(format!("{} halaman Ultralight/NTAG", ul.pages.len()));
        }
        if !self.ndef_records.is_empty() {
            parts.push(format!("{} rekaman NDEF", self.ndef_records.len()));
        }
        if self.iso_dep.is_some() {
            parts.push(String::from("Profil ISO-DEP"));
        }
        if parts.is_empty() {
            String::from("Identitas UID & parameter RF (ATQA/SAK)")
        } else {
            parts.join(", ")
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultData {
    pub version: u32,
    pub theme: ThemePreference,
    pub active_hce_card_id: Option<String>,
    pub cards: Vec<AccessCardProfile>,
}

impl Default for VaultData {
    fn default() -> Self {
        Self {
            version: 1,
            theme: ThemePreference::Dark,
            active_hce_card_id: None,
            cards: Vec::new(),
        }
    }
}

impl VaultData {
    pub fn active_card(&self) -> Option<&AccessCardProfile> {
        let id = self.active_hce_card_id.as_deref()?;
        self.cards.iter().find(|c| c.id == id)
    }

    pub fn upsert_card(&mut self, mut card: AccessCardProfile) -> String {
        if card.id.is_empty() {
            card.id = generate_card_id(&card.uid);
        }
        card.recompute_family();
        let id = card.id.clone();

        if let Some(existing) = self.cards.iter_mut().find(|c| c.id == id) {
            *existing = card;
        } else {
            self.cards.insert(0, card);
        }

        if self.active_hce_card_id.is_none() {
            self.active_hce_card_id = Some(id.clone());
        }
        id
    }

    pub fn delete_card(&mut self, card_id: &str) -> bool {
        let before = self.cards.len();
        self.cards.retain(|c| c.id != card_id);
        if self.active_hce_card_id.as_deref() == Some(card_id) {
            self.active_hce_card_id = self.cards.first().map(|c| c.id.clone());
        }
        self.cards.len() < before
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct EncryptedBackupEnvelope {
    magic: String,
    kdf_rounds: u32,
    salt_hex: String,
    nonce_hex: String,
    ciphertext_hex: String,
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn generate_card_id(uid: &[u8]) -> String {
    let mut rnd = [0u8; 4];
    let _ = getrandom::getrandom(&mut rnd);
    let mut hasher = Sha256::new();
    hasher.update(uid);
    hasher.update(now_unix_secs().to_le_bytes());
    hasher.update(rnd);
    let digest = hasher.finalize();
    crate::core::hex_util::bytes_to_hex_upper(&digest[..8])
}

pub fn vault_file_path(dir: &Path) -> PathBuf {
    dir.join("kuncinfc_vault.json")
}

pub fn load_vault_from_dir(dir: &Path) -> Result<VaultData, String> {
    let path = vault_file_path(dir);
    if !path.exists() {
        return Ok(VaultData::default());
    }
    let text = fs::read_to_string(&path)
        .map_err(|e| format!("Gagal membaca brankas kartu di {}: {}", path.display(), e))?;
    serde_json::from_str::<VaultData>(&text)
        .map_err(|e| format!("Format berkas brankas rusak atau tidak dikenali: {}", e))
}

pub fn save_vault_to_dir(dir: &Path, vault: &VaultData) -> Result<(), String> {
    fs::create_dir_all(dir)
        .map_err(|e| format!("Gagal membuat direktori penyimpanan {}: {}", dir.display(), e))?;
    let final_path = vault_file_path(dir);
    let tmp_path = dir.join("kuncinfc_vault.json.tmp");
    let serialized = serde_json::to_string_pretty(vault)
        .map_err(|e| format!("Gagal menyusun JSON brankas: {}", e))?;
    fs::write(&tmp_path, serialized.as_bytes())
        .map_err(|e| format!("Gagal menulis berkas sementara brankas: {}", e))?;
    fs::rename(&tmp_path, &final_path).or_else(|_| {
        fs::copy(&tmp_path, &final_path)
            .map(|_| {
                let _ = fs::remove_file(&tmp_path);
            })
            .map_err(|e| format!("Gagal menyimpan berkas brankas utama: {}", e))
    })
}

pub fn export_encrypted_backup(vault: &VaultData, passphrase: &str) -> Result<String, String> {
    if passphrase.trim().len() < 6 {
        return Err(String::from(
            "Kata sandi cadangan minimal 6 karakter agar enkripsi aman.",
        ));
    }
    let plaintext = serde_json::to_vec(vault)
        .map_err(|e| format!("Gagal serialisasi data kartu: {}", e))?;

    let mut salt = [0u8; 16];
    let mut nonce_bytes = [0u8; 12];
    getrandom::getrandom(&mut salt).map_err(|e| format!("Gagal membuat salt acak: {}", e))?;
    getrandom::getrandom(&mut nonce_bytes)
        .map_err(|e| format!("Gagal membuat nonce acak: {}", e))?;

    let rounds = 50_000u32;
    let key_bytes = derive_key_sha256(passphrase.as_bytes(), &salt, rounds);
    let cipher = ChaCha20Poly1305::new(Key::from_slice(&key_bytes));
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), plaintext.as_ref())
        .map_err(|_| String::from("Enkripsi ChaCha20-Poly1305 gagal."))?;

    let env = EncryptedBackupEnvelope {
        magic: String::from("KUNCINFC_ENC_V1"),
        kdf_rounds: rounds,
        salt_hex: crate::core::hex_util::bytes_to_hex_upper(&salt),
        nonce_hex: crate::core::hex_util::bytes_to_hex_upper(&nonce_bytes),
        ciphertext_hex: crate::core::hex_util::bytes_to_hex_upper(&ciphertext),
    };
    serde_json::to_string_pretty(&env)
        .map_err(|e| format!("Gagal membentuk paket cadangan: {}", e))
}

pub fn import_encrypted_backup(payload_json: &str, passphrase: &str) -> Result<VaultData, String> {
    let env: EncryptedBackupEnvelope = serde_json::from_str(payload_json)
        .map_err(|_| String::from("Format teks cadangan terenkripsi tidak valid."))?;

    if env.magic != "KUNCINFC_ENC_V1" {
        return Err(String::from("Versi paket cadangan tidak didukung."));
    }
    let salt = crate::core::hex_util::parse_hex_clean(&env.salt_hex)?;
    let nonce_bytes = crate::core::hex_util::parse_hex_clean(&env.nonce_hex)?;
    let ciphertext = crate::core::hex_util::parse_hex_clean(&env.ciphertext_hex)?;

    if nonce_bytes.len() != 12 {
        return Err(String::from("Panjang nonce cadangan tidak valid."));
    }

    let key_bytes = derive_key_sha256(passphrase.as_bytes(), &salt, env.kdf_rounds.max(1));
    let cipher = ChaCha20Poly1305::new(Key::from_slice(&key_bytes));
    let plaintext = cipher
        .decrypt(Nonce::from_slice(&nonce_bytes), ciphertext.as_ref())
        .map_err(|_| String::from("Kata sandi salah atau data cadangan telah berubah."))?;

    serde_json::from_slice::<VaultData>(&plaintext)
        .map_err(|e| format!("Isi brankas setelah dekripsi tidak valid: {}", e))
}

fn derive_key_sha256(passphrase: &[u8], salt: &[u8], rounds: u32) -> [u8; 32] {
    let mut state = [0u8; 32];
    let mut initial = Sha256::new();
    initial.update(b"KUNCINFC-KDF-V1:");
    initial.update(salt);
    initial.update(passphrase);
    state.copy_from_slice(&initial.finalize());

    for round in 0..rounds {
        let mut h = Sha256::new();
        h.update(state);
        h.update(round.to_le_bytes());
        h.update(salt);
        state.copy_from_slice(&h.finalize());
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_encrypted_vault_backup() {
        let mut vault = VaultData::default();
        let card = AccessCardProfile {
            id: String::from("CARD01"),
            name: String::from("Lift Apartemen Tower A"),
            category: CardCategory::Apartemen,
            location_note: String::from("Lobi Utara"),
            uid: vec![0x04, 0x88, 0x19, 0xC2],
            atqa: Some([0x04, 0x00]),
            sak: Some(0x08),
            techs: vec![String::from("android.nfc.tech.MifareClassic")],
            family: CardFamily::MifareClassic1K,
            ndef_records: Vec::new(),
            mifare_classic: None,
            ultralight: None,
            iso_dep: None,
            custom_hce_aid: None,
            custom_apdu_rules: Vec::new(),
            saved_at_unix_secs: 1_700_000_000,
            last_used_unix_secs: None,
        };
        vault.upsert_card(card);

        let encrypted = export_encrypted_backup(&vault, "sandi-kuat-2026").expect("encrypt ok");
        assert!(import_encrypted_backup(&encrypted, "sandi-salah").is_err());

        let restored = import_encrypted_backup(&encrypted, "sandi-kuat-2026").expect("decrypt ok");
        assert_eq!(restored.cards.len(), 1);
        assert_eq!(restored.cards[0].name, "Lift Apartemen Tower A");
    }
}
