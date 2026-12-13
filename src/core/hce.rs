use serde::{Deserialize, Serialize};

use crate::core::hex_util::bytes_to_spaced_hex;
use crate::core::ndef::{encode_ndef_message, NdefRecordData};

// NFC Forum Type 4 Tag NDEF Application AID: D2 76 00 00 85 01 01
pub const NDEF_TYPE4_AID: [u8; 7] = [0xD2, 0x76, 0x00, 0x00, 0x85, 0x01, 0x01];
// Default KunciNFC Custom Access AID registered in apduservice.xml: F0 4B 55 4E 43 49 01 ("KUNCI" + 01)
pub const KUNCINFC_CUSTOM_AID: [u8; 7] = [0xF0, 0x4B, 0x55, 0x4E, 0x43, 0x49, 0x01];

const SW_OK: [u8; 2] = [0x90, 0x00];
const SW_FILE_NOT_FOUND: [u8; 2] = [0x6A, 0x82];
const SW_WRONG_LENGTH: [u8; 2] = [0x67, 0x00];
const SW_WRONG_P1P2: [u8; 2] = [0x6A, 0x86];
const SW_INS_NOT_SUPPORTED: [u8; 2] = [0x6D, 0x00];
const SW_CONDITIONS_NOT_SATISFIED: [u8; 2] = [0x69, 0x85];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomApduRule {
    pub label: String,
    pub match_prefix: Vec<u8>,
    pub response_payload: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApduLogEntry {
    pub timestamp_unix_secs: u64,
    pub card_name: String,
    pub command_hex: String,
    pub response_hex: String,
    pub summary: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SelectedFile {
    None,
    NdefAppSelected,
    CapabilityContainer,
    NdefDataFile,
    CustomAidSelected,
}

#[derive(Debug, Clone)]
pub struct HceEmulatorSession {
    selected: SelectedFile,
}

impl Default for HceEmulatorSession {
    fn default() -> Self {
        Self {
            selected: SelectedFile::None,
        }
    }
}

impl HceEmulatorSession {
    pub fn reset(&mut self) {
        self.selected = SelectedFile::None;
    }

    pub fn process_apdu(
        &mut self,
        command: &[u8],
        card_uid: &[u8],
        ndef_records: &[NdefRecordData],
        custom_aid: Option<&[u8]>,
        custom_rules: &[CustomApduRule],
    ) -> (Vec<u8>, String) {
        if command.len() < 4 {
            return (
                SW_WRONG_LENGTH.to_vec(),
                String::from("APDU terlalu pendek (< 4 byte)"),
            );
        }

        // Check custom prefix rules first so proprietary apartment/office readers match immediately.
        for rule in custom_rules {
            if !rule.match_prefix.is_empty() && command.starts_with(&rule.match_prefix) {
                let mut resp = rule.response_payload.clone();
                if resp.len() < 2 || resp[resp.len() - 2..] != SW_OK {
                    resp.extend_from_slice(&SW_OK);
                }
                return (
                    resp,
                    format!("Aturan APDU Kustom cocok: {}", rule.label),
                );
            }
        }

        let cla = command[0];
        let ins = command[1];
        let p1 = command[2];
        let p2 = command[3];

        match (cla, ins) {
            // ISO 7816-4 SELECT (00 A4 ...)
            (0x00, 0xA4) => self.handle_select(command, p1, p2, card_uid, custom_aid),
            // ISO 7816-4 READ BINARY (00 B0 offset_hi offset_lo le)
            (0x00, 0xB0) => self.handle_read_binary(command, p1, p2, card_uid, ndef_records),
            // Custom GET UID / TOKEN command (80 CA 00 00) used by many ACR122U / smart-gate readers
            (0x80, 0xCA) | (0xFF, 0xCA) => {
                let mut resp = card_uid.to_vec();
                resp.extend_from_slice(&SW_OK);
                (
                    resp,
                    format!(
                        "Permintaan identitas token dijawab ({} byte)",
                        card_uid.len()
                    ),
                )
            }
            _ => (
                SW_INS_NOT_SUPPORTED.to_vec(),
                format!("Instruksi APDU tidak dikenal (CLA {:02X} INS {:02X})", cla, ins),
            ),
        }
    }

    fn handle_select(
        &mut self,
        command: &[u8],
        p1: u8,
        p2: u8,
        card_uid: &[u8],
        custom_aid: Option<&[u8]>,
    ) -> (Vec<u8>, String) {
        if command.len() < 5 {
            return (
                SW_WRONG_LENGTH.to_vec(),
                String::from("SELECT tanpa panjang Lc"),
            );
        }
        let lc = command[4] as usize;
        if command.len() < 5 + lc {
            return (
                SW_WRONG_LENGTH.to_vec(),
                String::from("Data SELECT lebih pendek dari Lc"),
            );
        }
        let data = &command[5..5 + lc];

        // SELECT by AID (P1 = 0x04)
        if p1 == 0x04 {
            if data == NDEF_TYPE4_AID {
                self.selected = SelectedFile::NdefAppSelected;
                return (
                    SW_OK.to_vec(),
                    String::from("SELECT AID NFC Forum Type 4 NDEF berhasil"),
                );
            }
            if data == KUNCINFC_CUSTOM_AID || custom_aid.is_some_and(|aid| !aid.is_empty() && aid == data) {
                self.selected = SelectedFile::CustomAidSelected;
                // Return virtual token UID + 9000 on KunciNFC custom AID select.
                let mut resp = card_uid.to_vec();
                resp.extend_from_slice(&SW_OK);
                return (
                    resp,
                    format!(
                        "SELECT AID Akses Kustom ({}) berhasil",
                        bytes_to_spaced_hex(data, "")
                    ),
                );
            }
            self.selected = SelectedFile::None;
            return (
                SW_FILE_NOT_FOUND.to_vec(),
                format!("AID tidak terdaftar pada kartu aktif: {}", bytes_to_spaced_hex(data, "")),
            );
        }

        // SELECT by File ID inside Type 4 Tag (P1 = 0x00, P2 = 0x0C or 0x00)
        if p1 == 0x00 && (p2 == 0x0C || p2 == 0x00) && lc == 2 {
            match [data[0], data[1]] {
                [0xE1, 0x03] => {
                    self.selected = SelectedFile::CapabilityContainer;
                    return (
                        SW_OK.to_vec(),
                        String::from("SELECT berkas Capability Container (E103)"),
                    );
                }
                [0xE1, 0x04] => {
                    self.selected = SelectedFile::NdefDataFile;
                    return (
                        SW_OK.to_vec(),
                        String::from("SELECT berkas data NDEF (E104)"),
                    );
                }
                _ => {
                    return (
                        SW_FILE_NOT_FOUND.to_vec(),
                        format!("ID berkas {:02X}{:02X} tidak ditemukan", data[0], data[1]),
                    );
                }
            }
        }

        (
            SW_WRONG_P1P2.to_vec(),
            format!("Parameter SELECT tidak didukung (P1 {:02X} P2 {:02X})", p1, p2),
        )
    }

    fn handle_read_binary(
        &self,
        command: &[u8],
        p1: u8,
        p2: u8,
        card_uid: &[u8],
        ndef_records: &[NdefRecordData],
    ) -> (Vec<u8>, String) {
        let offset = u16::from_be_bytes([p1, p2]) as usize;
        let le = match command.get(4).copied() {
            Some(0) => 256usize,
            Some(n) => n as usize,
            None => 256usize,
        };

        let file_bytes: Vec<u8> = match self.selected {
            SelectedFile::CapabilityContainer => build_type4_cc_file(2048),
            SelectedFile::NdefDataFile => {
                let raw_ndef = if ndef_records.is_empty() {
                    // Fallback deterministic NDEF record carrying stored card UID token if card had no NDEF.
                    let fallback = vec![NdefRecordData::new_text(
                        "id",
                        &format!("KUNCINFC:{}", bytes_to_spaced_hex(card_uid, "")),
                    )];
                    encode_ndef_message(&fallback)
                } else {
                    encode_ndef_message(ndef_records)
                };
                let mut t4_file = Vec::with_capacity(2 + raw_ndef.len());
                t4_file.extend_from_slice(&(raw_ndef.len() as u16).to_be_bytes());
                t4_file.extend_from_slice(&raw_ndef);
                t4_file
            }
            SelectedFile::CustomAidSelected => card_uid.to_vec(),
            SelectedFile::None | SelectedFile::NdefAppSelected => {
                return (
                    SW_CONDITIONS_NOT_SATISFIED.to_vec(),
                    String::from("READ BINARY ditolak karena belum memilih berkas (E103/E104)"),
                );
            }
        };

        if offset >= file_bytes.len() {
            return (
                SW_WRONG_P1P2.to_vec(),
                format!("Offset baca {} melebihi ukuran berkas ({} byte)", offset, file_bytes.len()),
            );
        }

        let end = (offset + le).min(file_bytes.len());
        let mut resp = file_bytes[offset..end].to_vec();
        resp.extend_from_slice(&SW_OK);
        (
            resp,
            format!("READ BINARY {} byte pada offset {}", end - offset, offset),
        )
    }
}

// Builds standard 15-byte NFC Forum Type 4 Tag v2.0 Capability Container (CC) file.
fn build_type4_cc_file(max_ndef_size: u16) -> Vec<u8> {
    let size_bytes = max_ndef_size.to_be_bytes();
    vec![
        0x00, 0x0F, // CCLEN = 15 bytes
        0x20, // Mapping Version 2.0
        0x00, 0xFA, // MLe = 250 bytes max R-APDU data
        0x00, 0xFA, // MLc = 250 bytes max C-APDU data
        0x04, // NDEF File Control TLV tag
        0x06, // Length = 6 bytes
        0xE1, 0x04, // File Identifier E104
        size_bytes[0],
        size_bytes[1], // Max NDEF size
        0x00, // Read access granted without security
        0xFF, // Write access denied (read-only emulated badge)
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_ndef_type4_hce_handshake() {
        let mut session = HceEmulatorSession::default();
        let uid = [0x04, 0xB1, 0x22, 0x9A];
        let records = vec![NdefRecordData::new_text("id", "Gate-Cluster-Utara-08")];

        // 1. SELECT Type 4 Tag NDEF Application AID
        let select_aid = [
            0x00, 0xA4, 0x04, 0x00, 0x07, 0xD2, 0x76, 0x00, 0x00, 0x85, 0x01, 0x01, 0x00,
        ];
        let (r1, _) = session.process_apdu(&select_aid, &uid, &records, None, &[]);
        assert_eq!(r1, vec![0x90, 0x00]);

        // 2. SELECT CC file E103
        let select_cc = [0x00, 0xA4, 0x00, 0x0C, 0x02, 0xE1, 0x03];
        let (r2, _) = session.process_apdu(&select_cc, &uid, &records, None, &[]);
        assert_eq!(r2, vec![0x90, 0x00]);

        // 3. READ BINARY CC file (15 bytes)
        let read_cc = [0x00, 0xB0, 0x00, 0x00, 0x0F];
        let (r3, _) = session.process_apdu(&read_cc, &uid, &records, None, &[]);
        assert_eq!(r3.len(), 17);
        assert_eq!(&r3[15..17], &[0x90, 0x00]);

        // 4. SELECT NDEF file E104
        let select_ndef = [0x00, 0xA4, 0x00, 0x0C, 0x02, 0xE1, 0x04];
        let (r4, _) = session.process_apdu(&select_ndef, &uid, &records, None, &[]);
        assert_eq!(r4, vec![0x90, 0x00]);

        // 5. READ BINARY NDEF length (first 2 bytes)
        let read_len = [0x00, 0xB0, 0x00, 0x00, 0x02];
        let (r5, _) = session.process_apdu(&read_len, &uid, &records, None, &[]);
        assert_eq!(&r5[2..4], &[0x90, 0x00]);
        let ndef_len = u16::from_be_bytes([r5[0], r5[1]]) as usize;
        assert!(ndef_len > 10);

        // 6. READ BINARY full NDEF payload
        let read_body = [0x00, 0xB0, 0x00, 0x02, ndef_len as u8];
        let (r6, _) = session.process_apdu(&read_body, &uid, &records, None, &[]);
        let parsed = crate::core::ndef::parse_ndef_message(&r6[..ndef_len]).expect("valid ndef");
        assert_eq!(parsed, records);
    }

    #[test]
    fn custom_aid_and_custom_rule_emulation() {
        let mut session = HceEmulatorSession::default();
        let uid = [0xAA, 0xBB, 0xCC, 0xDD];
        let custom_aid = [0xF0, 0x10, 0x20, 0x30, 0x40];
        let rules = vec![CustomApduRule {
            label: String::from("Baca Token Apartemen"),
            match_prefix: vec![0x80, 0x10, 0x00, 0x00],
            response_payload: vec![0xDE, 0xAD, 0xBE, 0xEF],
        }];

        let select_custom = [0x00, 0xA4, 0x04, 0x00, 0x05, 0xF0, 0x10, 0x20, 0x30, 0x40];
        let (r1, _) = session.process_apdu(&select_custom, &uid, &[], Some(&custom_aid), &rules);
        assert_eq!(r1, vec![0xAA, 0xBB, 0xCC, 0xDD, 0x90, 0x00]);

        let (r2, _) =
            session.process_apdu(&[0x80, 0x10, 0x00, 0x00, 0x04], &uid, &[], Some(&custom_aid), &rules);
        assert_eq!(r2, vec![0xDE, 0xAD, 0xBE, 0xEF, 0x90, 0x00]);
    }
}
