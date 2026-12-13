use std::fmt::Write;

pub fn bytes_to_hex_upper(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut out, "{:02X}", b);
    }
    out
}

pub fn bytes_to_spaced_hex(bytes: &[u8], separator: &str) -> String {
    bytes
        .iter()
        .map(|b| format!("{:02X}", b))
        .collect::<Vec<_>>()
        .join(separator)
}

pub fn format_uid(uid: &[u8]) -> String {
    if uid.is_empty() {
        return String::from("UID Kosong");
    }
    bytes_to_spaced_hex(uid, " : ")
}

// Accepts raw hex with optional spaces, colons, or hyphens.
pub fn parse_hex_clean(input: &str) -> Result<Vec<u8>, String> {
    let filtered: String = input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ':' && *c != '-')
        .collect();

    if filtered.is_empty() {
        return Ok(Vec::new());
    }
    if filtered.len() % 2 != 0 {
        return Err(format!(
            "Panjang karakter heksadesimal harus genap (ditemukan {} karakter).",
            filtered.len()
        ));
    }

    let mut bytes = Vec::with_capacity(filtered.len() / 2);
    for idx in (0..filtered.len()).step_by(2) {
        let slice = &filtered[idx..idx + 2];
        let val = u8::from_str_radix(slice, 16)
            .map_err(|_| format!("Karakter bukan heksadesimal valid: '{}'.", slice))?;
        bytes.push(val);
    }
    Ok(bytes)
}

pub fn ascii_preview(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            if (0x20..=0x7E).contains(&b) {
                b as char
            } else {
                '.'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_hex_and_uid_formatting() {
        let raw = parse_hex_clean("04 : a2 - 9c 11").expect("valid hex");
        assert_eq!(raw, vec![0x04, 0xA2, 0x9C, 0x11]);
        assert_eq!(format_uid(&raw), "04 : A2 : 9C : 11");
        assert_eq!(bytes_to_hex_upper(&raw), "04A29C11");
    }

    #[test]
    fn rejects_odd_or_invalid_hex() {
        assert!(parse_hex_clean("04A").is_err());
        assert!(parse_hex_clean("04ZZ").is_err());
    }
}
