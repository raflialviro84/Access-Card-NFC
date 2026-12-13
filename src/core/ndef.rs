use serde::{Deserialize, Serialize};

use crate::core::hex_util::bytes_to_spaced_hex;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NdefRecordData {
    pub tnf: u8,
    pub record_type: Vec<u8>,
    pub id: Vec<u8>,
    pub payload: Vec<u8>,
}

impl NdefRecordData {
    pub fn new_text(lang: &str, text: &str) -> Self {
        let lang_bytes = lang.as_bytes();
        let lang_len = (lang_bytes.len().min(63)) as u8;
        let mut payload = Vec::with_capacity(1 + lang_len as usize + text.len());
        payload.push(lang_len);
        payload.extend_from_slice(&lang_bytes[..lang_len as usize]);
        payload.extend_from_slice(text.as_bytes());
        Self {
            tnf: 0x01,
            record_type: vec![b'T'],
            id: Vec::new(),
            payload,
        }
    }

    pub fn new_uri(uri: &str) -> Self {
        let (code, rest) = compress_uri_prefix(uri);
        let mut payload = Vec::with_capacity(1 + rest.len());
        payload.push(code);
        payload.extend_from_slice(rest.as_bytes());
        Self {
            tnf: 0x01,
            record_type: vec![b'U'],
            id: Vec::new(),
            payload,
        }
    }

    pub fn new_mime(mime_type: &str, data: Vec<u8>) -> Self {
        Self {
            tnf: 0x02,
            record_type: mime_type.as_bytes().to_vec(),
            id: Vec::new(),
            payload: data,
        }
    }

    pub fn human_summary(&self) -> String {
        match (self.tnf, self.record_type.as_slice()) {
            (0x01, b"T") => {
                if let Some(&status) = self.payload.first() {
                    let is_utf16 = (status & 0x80) != 0;
                    let lang_len = (status & 0x3F) as usize;
                    if !is_utf16 && self.payload.len() >= 1 + lang_len {
                        let lang = String::from_utf8_lossy(&self.payload[1..1 + lang_len]);
                        let body = String::from_utf8_lossy(&self.payload[1 + lang_len..]);
                        return format!("Teks ({}): {}", lang, body);
                    }
                }
                format!("Rekaman Teks ({} byte)", self.payload.len())
            }
            (0x01, b"U") => {
                if let Some((&code, rest)) = self.payload.split_first() {
                    let prefix = expand_uri_prefix(code);
                    let tail = String::from_utf8_lossy(rest);
                    return format!("URI: {}{}", prefix, tail);
                }
                String::from("URI Kosong")
            }
            (0x02, mime) => {
                let mime_str = String::from_utf8_lossy(mime);
                if let Ok(utf8) = std::str::from_utf8(&self.payload) {
                    if utf8.chars().all(|c| !c.is_control() || c == '\n') {
                        return format!("MIME ({}): {}", mime_str, utf8);
                    }
                }
                format!(
                    "MIME ({}): {}",
                    mime_str,
                    bytes_to_spaced_hex(&self.payload, " ")
                )
            }
            (0x04, ext) => {
                let ext_str = String::from_utf8_lossy(ext);
                format!(
                    "Eksternal ({}): {}",
                    ext_str,
                    bytes_to_spaced_hex(&self.payload, " ")
                )
            }
            _ => format!(
                "TNF 0x{:02X} ({} byte): {}",
                self.tnf,
                self.payload.len(),
                bytes_to_spaced_hex(&self.payload, " ")
            ),
        }
    }
}

pub fn parse_ndef_message(raw: &[u8]) -> Result<Vec<NdefRecordData>, String> {
    if raw.is_empty() {
        return Ok(Vec::new());
    }

    let mut records = Vec::new();
    let mut pos = 0;

    while pos < raw.len() {
        let header = raw[pos];
        pos += 1;

        let me = (header & 0x40) != 0;
        let cf = (header & 0x20) != 0;
        let sr = (header & 0x10) != 0;
        let il = (header & 0x08) != 0;
        let tnf = header & 0x07;

        if cf {
            return Err(String::from(
                "Rekaman NDEF terfragmentasi (chunked) tidak didukung dalam satu blok.",
            ));
        }
        if pos >= raw.len() {
            return Err(String::from("Header NDEF terpotong sebelum panjang tipe."));
        }

        let type_len = raw[pos] as usize;
        pos += 1;

        let payload_len = if sr {
            if pos >= raw.len() {
                return Err(String::from("Panjang payload NDEF pendek terpotong."));
            }
            let len = raw[pos] as usize;
            pos += 1;
            len
        } else {
            if pos + 4 > raw.len() {
                return Err(String::from("Panjang payload NDEF 32-bit terpotong."));
            }
            let len = u32::from_be_bytes([raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]])
                as usize;
            pos += 4;
            len
        };

        let id_len = if il {
            if pos >= raw.len() {
                return Err(String::from("Panjang ID NDEF terpotong."));
            }
            let len = raw[pos] as usize;
            pos += 1;
            len
        } else {
            0
        };

        if pos + type_len + id_len + payload_len > raw.len() {
            return Err(String::from("Isi rekaman NDEF melebihi ukuran pesan."));
        }

        let record_type = raw[pos..pos + type_len].to_vec();
        pos += type_len;

        let id = raw[pos..pos + id_len].to_vec();
        pos += id_len;

        let payload = raw[pos..pos + payload_len].to_vec();
        pos += payload_len;

        records.push(NdefRecordData {
            tnf,
            record_type,
            id,
            payload,
        });

        if me {
            break;
        }
    }

    Ok(records)
}

pub fn encode_ndef_message(records: &[NdefRecordData]) -> Vec<u8> {
    if records.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    let total = records.len();

    for (idx, rec) in records.iter().enumerate() {
        let mb = idx == 0;
        let me = idx + 1 == total;
        let sr = rec.payload.len() <= 255;
        let il = !rec.id.is_empty();

        let mut header = rec.tnf & 0x07;
        if mb {
            header |= 0x80;
        }
        if me {
            header |= 0x40;
        }
        if sr {
            header |= 0x10;
        }
        if il {
            header |= 0x08;
        }

        out.push(header);
        out.push(rec.record_type.len() as u8);

        if sr {
            out.push(rec.payload.len() as u8);
        } else {
            out.extend_from_slice(&(rec.payload.len() as u32).to_be_bytes());
        }

        if il {
            out.push(rec.id.len() as u8);
        }

        out.extend_from_slice(&rec.record_type);
        if il {
            out.extend_from_slice(&rec.id);
        }
        out.extend_from_slice(&rec.payload);
    }

    out
}

fn compress_uri_prefix(uri: &str) -> (u8, &str) {
    const PREFIXES: &[(u8, &str)] = &[
        (0x01, "http://www."),
        (0x02, "https://www."),
        (0x03, "http://"),
        (0x04, "https://"),
        (0x05, "tel:"),
        (0x06, "mailto:"),
    ];
    for &(code, prefix) in PREFIXES {
        if let Some(rest) = uri.strip_prefix(prefix) {
            return (code, rest);
        }
    }
    (0x00, uri)
}

fn expand_uri_prefix(code: u8) -> &'static str {
    match code {
        0x01 => "http://www.",
        0x02 => "https://www.",
        0x03 => "http://",
        0x04 => "https://",
        0x05 => "tel:",
        0x06 => "mailto:",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_ndef_text_and_uri() {
        let records = vec![
            NdefRecordData::new_text("id", "Akses Tower B-1204"),
            NdefRecordData::new_uri("https://kuncinfc.local/gate/12"),
        ];
        let bytes = encode_ndef_message(&records);
        let parsed = parse_ndef_message(&bytes).expect("parse encoded ndef");
        assert_eq!(parsed, records);
        assert_eq!(parsed[0].human_summary(), "Teks (id): Akses Tower B-1204");
        assert_eq!(
            parsed[1].human_summary(),
            "URI: https://kuncinfc.local/gate/12"
        );
    }
}
