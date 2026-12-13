use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardFamily {
    MifareClassic1K,
    MifareClassic4K,
    MifareMini,
    MifareUltralight,
    Ntag21x,
    MifareDesfire,
    IsoDepSmartCard,
    NfcB,
    NfcF,
    NfcV,
    UnknownNfcA,
}

impl CardFamily {
    pub fn label(&self) -> &'static str {
        match self {
            Self::MifareClassic1K => "MIFARE Classic 1K",
            Self::MifareClassic4K => "MIFARE Classic 4K",
            Self::MifareMini => "MIFARE Mini 320B",
            Self::MifareUltralight => "MIFARE Ultralight",
            Self::Ntag21x => "NFC Forum Type 2 (NTAG21x)",
            Self::MifareDesfire => "MIFARE DESFire (ISO-DEP)",
            Self::IsoDepSmartCard => "Kartu Pintar ISO 14443-4 (ISO-DEP)",
            Self::NfcB => "ISO 14443-3B (NFC-B)",
            Self::NfcF => "JIS X 6319-4 / FeliCa (NFC-F)",
            Self::NfcV => "ISO 15693 Vicinity (NFC-V)",
            Self::UnknownNfcA => "ISO 14443-3A (NFC-A Umum)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EmulationCapability {
    // Reader uses ISO 14443-4 AID + APDU or NFC Forum Type 4 NDEF; Android HCE works directly.
    DirectPhoneHce {
        reason: String,
    },
    // Card has ISO-DEP, but may enforce hardware cryptographic challenge-response (e.g. DESFire EV1/EV2).
    PartialIsoDepHce {
        reason: String,
    },
    // Reader likely checks Layer-3 UID or MIFARE Classic Crypto1 sectors, which unrooted Android HCE does not spoof.
    RequiresPhysicalBackupOrAidEnrollment {
        reason: String,
    },
}

impl EmulationCapability {
    pub fn badge_text(&self) -> &'static str {
        match self {
            Self::DirectPhoneHce { .. } => "HCE Ponsel Siap",
            Self::PartialIsoDepHce { .. } => "HCE Terbatas (Cek Enkripsi)",
            Self::RequiresPhysicalBackupOrAidEnrollment { .. } => "Perlu Duplikat Fisik CUID",
        }
    }

    pub fn explanation(&self) -> &str {
        match self {
            Self::DirectPhoneHce { reason }
            | Self::PartialIsoDepHce { reason }
            | Self::RequiresPhysicalBackupOrAidEnrollment { reason } => reason,
        }
    }
}

pub fn identify_card_family(
    uid_len: usize,
    atqa: Option<[u8; 2]>,
    sak: Option<u8>,
    techs: &[String],
    ultralight_page_count: usize,
) -> CardFamily {
    let has_tech = |needle: &str| techs.iter().any(|t| t.ends_with(needle));

    if let Some(s) = sak {
        // NXP AN10833 SAK bitmask identification rules.
        match s {
            0x08 | 0x88 => return CardFamily::MifareClassic1K,
            0x18 => return CardFamily::MifareClassic4K,
            0x09 => return CardFamily::MifareMini,
            0x00 => {
                if ultralight_page_count > 40 || uid_len == 7 && atqa == Some([0x44, 0x00]) {
                    if ultralight_page_count >= 45 {
                        return CardFamily::Ntag21x;
                    }
                    return CardFamily::MifareUltralight;
                }
                return CardFamily::MifareUltralight;
            }
            0x20 => {
                if atqa == Some([0x44, 0x03]) || atqa == Some([0x03, 0x44]) {
                    return CardFamily::MifareDesfire;
                }
                return CardFamily::IsoDepSmartCard;
            }
            0x28 | 0x38 => return CardFamily::IsoDepSmartCard,
            _ => {}
        }
    }

    if has_tech("MifareClassic") {
        return CardFamily::MifareClassic1K;
    }
    if has_tech("MifareUltralight") {
        if ultralight_page_count >= 45 {
            return CardFamily::Ntag21x;
        }
        return CardFamily::MifareUltralight;
    }
    if has_tech("IsoDep") {
        return CardFamily::IsoDepSmartCard;
    }
    if has_tech("NfcB") {
        return CardFamily::NfcB;
    }
    if has_tech("NfcF") {
        return CardFamily::NfcF;
    }
    if has_tech("NfcV") {
        return CardFamily::NfcV;
    }
    CardFamily::UnknownNfcA
}

pub fn analyze_emulation_capability(
    family: CardFamily,
    has_ndef: bool,
    has_custom_hce_rules: bool,
) -> EmulationCapability {
    match family {
        CardFamily::IsoDepSmartCard if has_ndef || has_custom_hce_rules => {
            EmulationCapability::DirectPhoneHce {
                reason: String::from(
                    "Kartu ini berkomunikasi lewat ISO 14443-4 (APDU/NDEF). Ponsel Android dapat langsung mengemulasikannya melalui Host Card Emulation (HCE).",
                ),
            }
        }
        CardFamily::MifareDesfire | CardFamily::IsoDepSmartCard => {
            EmulationCapability::PartialIsoDepHce {
                reason: String::from(
                    "Kartu mendukung ISO-DEP (Layer 4). HCE ponsel berfungsi bila pembaca pintu memeriksa NDEF atau respons AID statis, tetapi tidak dapat meniru kunci kriptografi perangkat keras DESFire yang terkunci.",
                ),
            }
        }
        CardFamily::Ntag21x | CardFamily::MifareUltralight if has_ndef => {
            EmulationCapability::DirectPhoneHce {
                reason: String::from(
                    "Data NDEF kartu ini dapat diemulasikan ponsel sebagai NFC Forum Type 4 Tag (HCE) untuk pembaca NDEF, atau ditulis ulang ke stiker NTAG cadangan bila pembaca gerbang hanya memeriksa UID.",
                ),
            }
        }
        CardFamily::MifareClassic1K
        | CardFamily::MifareClassic4K
        | CardFamily::MifareMini
        | CardFamily::MifareUltralight
        | CardFamily::Ntag21x
        | CardFamily::UnknownNfcA => EmulationCapability::RequiresPhysicalBackupOrAidEnrollment {
            reason: String::from(
                "Sebagian besar pembaca apartemen/gerbang jenis ini membaca UID Layer-3 atau sektor Crypto1 MIFARE Classic. Android tanpa root mengacak UID ponsel demi keamanan firmware, sehingga gunakan fitur Tulis ke Kartu Cadangan (kartu/stiker CUID kosong) untuk duplikat fisik penuh, atau daftarkan mode HCE ponsel ke pengelola gedung bila sistem menerima kartu ISO-DEP/NDEF.",
            ),
        },
        CardFamily::NfcB | CardFamily::NfcF | CardFamily::NfcV => {
            EmulationCapability::RequiresPhysicalBackupOrAidEnrollment {
                reason: String::from(
                    "Protokol kartu ini tersimpan penuh di brankas ponsel sebagai cadangan data, namun layanan HCE standar Android difokuskan pada ISO 14443-4 (ISO-DEP Type A).",
                ),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_classic_1k_and_desfire() {
        let fam = identify_card_family(4, Some([0x04, 0x00]), Some(0x08), &[], 0);
        assert_eq!(fam, CardFamily::MifareClassic1K);

        let desfire = identify_card_family(7, Some([0x44, 0x03]), Some(0x20), &[], 0);
        assert_eq!(desfire, CardFamily::MifareDesfire);
    }
}
