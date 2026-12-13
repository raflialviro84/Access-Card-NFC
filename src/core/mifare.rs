use serde::{Deserialize, Serialize};

use crate::core::hex_util::parse_hex_clean;

// Publicly documented factory and NFC Forum default MIFARE Classic 6-byte keys.
pub const STANDARD_MIFARE_KEYS: [[u8; 6]; 8] = [
    [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF], // Factory transport key
    [0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5], // MAD directory key A
    [0xD3, 0xF7, 0xD3, 0xF7, 0xD3, 0xF7], // NFC Forum NDEF sector key A
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // Blank zero key
    [0xB0, 0xB1, 0xB2, 0xB3, 0xB4, 0xB5], // MAD default key B
    [0x4D, 0x3A, 0x99, 0xC3, 0x51, 0xDD], // Common NXP NDEF application key
    [0x1A, 0x98, 0x2C, 0x7E, 0x45, 0x9A], // Common standard hotel/transit public key
    [0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF], // Standard test deployment key
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MifareSectorDump {
    pub sector_index: u8,
    pub authenticated: bool,
    pub key_a: Option<[u8; 6]>,
    pub key_b: Option<[u8; 6]>,
    pub blocks: Vec<[u8; 16]>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MifareClassicDump {
    pub size_bytes: usize,
    pub sectors: Vec<MifareSectorDump>,
}

impl MifareClassicDump {
    pub fn readable_sector_count(&self) -> usize {
        self.sectors.iter().filter(|s| s.authenticated).count()
    }

    pub fn total_block_count(&self) -> usize {
        self.sectors.iter().map(|s| s.blocks.len()).sum()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UltralightDump {
    pub tag_variant: String,
    pub pages: Vec<[u8; 4]>,
}

pub fn parse_mifare_key_lines(multiline_input: &str) -> Result<Vec<[u8; 6]>, String> {
    let mut keys = Vec::new();
    for (idx, line) in multiline_input.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let raw = parse_hex_clean(trimmed)
            .map_err(|e| format!("Baris kunci {}: {}", idx + 1, e))?;
        if raw.len() != 6 {
            return Err(format!(
                "Baris kunci {} harus tepat 6 byte (12 karakter hex), ditemukan {} byte.",
                idx + 1,
                raw.len()
            ));
        }
        let mut arr = [0u8; 6];
        arr.copy_from_slice(&raw);
        if !keys.contains(&arr) {
            keys.push(arr);
        }
    }
    Ok(keys)
}

pub fn merged_key_dictionary(custom_keys: &[[u8; 6]]) -> Vec<[u8; 6]> {
    let mut out = Vec::with_capacity(custom_keys.len() + STANDARD_MIFARE_KEYS.len());
    for &k in custom_keys {
        if !out.contains(&k) {
            out.push(k);
        }
    }
    for &k in &STANDARD_MIFARE_KEYS {
        if !out.contains(&k) {
            out.push(k);
        }
    }
    out
}

// Validates bytes 6, 7, and 8 of a 16-byte MIFARE Classic sector trailer.
// Writing corrupted access bits permanently locks a physical sector.
pub fn validate_sector_trailer_access_bits(trailer: &[u8; 16]) -> bool {
    let b6 = trailer[6];
    let b7 = trailer[7];
    let b8 = trailer[8];

    let c1 = b7 >> 4;
    let c2 = b8 & 0x0F;
    let c3 = b8 >> 4;

    let c1_inv = (!b6) & 0x0F;
    let c2_inv = ((!b6) >> 4) & 0x0F;
    let c3_inv = (!b7) & 0x0F;

    c1 == c1_inv && c2 == c2_inv && c3 == c3_inv
}

// Builds a safe Block 0 for 4-byte UID Gen2/CUID blank cards with exact XOR BCC checksum.
// Wrong BCC breaks ISO 14443-3A anti-collision on CUID cards permanently.
pub fn build_safe_cuid_block0(
    uid_4byte: &[u8],
    sak: u8,
    atqa: [u8; 2],
    template_block0: Option<&[u8; 16]>,
) -> Result<[u8; 16], String> {
    if uid_4byte.len() != 4 {
        return Err(format!(
            "Penulisan Blok 0 CUID MIFARE Classic hanya berlaku untuk UID 4-byte (ditemukan {} byte).",
            uid_4byte.len()
        ));
    }
    let bcc = uid_4byte[0] ^ uid_4byte[1] ^ uid_4byte[2] ^ uid_4byte[3];

    let mut block0 = match template_block0 {
        Some(existing) => *existing,
        None => [
            0x00, 0x00, 0x00, 0x00, 0x00, sak, atqa[0], atqa[1], 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00,
        ],
    };

    block0[0..4].copy_from_slice(uid_4byte);
    block0[4] = bcc;
    block0[5] = sak;
    block0[6] = atqa[0];
    block0[7] = atqa[1];

    Ok(block0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_factory_mifare_access_bits() {
        let mut valid_trailer = [0xFFu8; 16];
        // Factory default access bits: FF 07 80 69
        valid_trailer[6] = 0xFF;
        valid_trailer[7] = 0x07;
        valid_trailer[8] = 0x80;
        valid_trailer[9] = 0x69;
        assert!(validate_sector_trailer_access_bits(&valid_trailer));

        valid_trailer[6] = 0xFE;
        assert!(!validate_sector_trailer_access_bits(&valid_trailer));
    }

    #[test]
    fn builds_safe_cuid_block0_with_exact_bcc() {
        let uid = [0x04, 0xA2, 0x9C, 0x11];
        let b0 = build_safe_cuid_block0(&uid, 0x08, [0x04, 0x00], None).expect("4-byte uid");
        assert_eq!(&b0[0..4], &uid);
        assert_eq!(b0[4], 0x04 ^ 0xA2 ^ 0x9C ^ 0x11);
        assert_eq!(b0[5], 0x08);
        assert_eq!(&b0[6..8], &[0x04, 0x00]);
    }

    #[test]
    fn rejects_7byte_uid_for_classic_cuid_block0() {
        let uid7 = [0x04, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66];
        assert!(build_safe_cuid_block0(&uid7, 0x08, [0x44, 0x00], None).is_err());
    }
}
