use crate::{
    Error,
    keys::{KeyIdentity, KeyRecord},
};
use std::{
    collections::BTreeSet,
    fs::File,
    io::{BufRead, BufReader, Read},
    path::Path,
};

pub struct SwitchKeys;

impl SwitchKeys {
    pub fn read(path: &Path) -> Result<Option<Vec<KeyRecord>>, Error> {
        const LIMIT: u64 = 16 << 20;
        if !path
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= LIMIT)
        {
            return Ok(None);
        }
        let file = File::open(path).map_err(|e| Error::io(path, e))?;
        let reader = BufReader::new(file.take(LIMIT + 1));
        let mut records = Vec::new();
        let mut ids = BTreeSet::new();
        for (index, line) in reader.lines().enumerate() {
            let line = match line {
                Ok(line) => line,
                Err(e) if e.kind() == std::io::ErrorKind::InvalidData && records.is_empty() => {
                    return Ok(None);
                }
                Err(e) => return Err(Error::io(path, e)),
            };
            let line = line
                .trim_start_matches('\u{feff}')
                .split(['#', ';'])
                .next()
                .unwrap_or_default()
                .trim();
            if line.is_empty() {
                continue;
            }
            let (name, hex) = line.split_once('=').unwrap_or((line, ""));
            let id = name.trim().to_ascii_lowercase();
            let invalid = || {
                Error::malformed(
                    "Switch keys",
                    format!("invalid record at line {}", index + 1),
                )
            };
            let Some((namespace, size)) = Self::classify(&id) else {
                if records.is_empty() {
                    return Ok(None);
                }
                return Err(invalid());
            };
            if !ids.insert(id.clone()) {
                return Err(Error::malformed("Switch keys", "duplicate record"));
            }
            let bytes = Self::decode(hex.trim(), size).ok_or_else(invalid)?;
            records.push(KeyRecord {
                title_id: (namespace == "content").then(|| id[..16].to_ascii_uppercase()),
                identity: KeyIdentity {
                    namespace: namespace.into(),
                    id,
                },
                bytes,
            });
        }
        Ok((!records.is_empty()).then_some(records))
    }

    fn decode(hex: &str, size: usize) -> Option<Vec<u8>> {
        if hex.len() != size * 2 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
            .collect()
    }

    fn classify(id: &str) -> Option<(&'static str, usize)> {
        if id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(("content", 16));
        }
        let size = match id {
            "header_key"
            | "header_key_source"
            | "sd_card_custom_storage_key_source"
            | "sd_card_save_key_source"
            | "sd_card_nca_key_source"
            | "sd_card_save_key"
            | "sd_card_nca_key"
            | "sd_card_custom_storage_key" => 32,
            "ssl_rsa_key" => 256,
            "eticket_rsa_keypair" => 528,
            "aes_kek_generation_source"
            | "aes_key_generation_source"
            | "bis_kek_source"
            | "device_key"
            | "device_key_4x"
            | "eticket_extended_kek"
            | "eticket_rsa_kek"
            | "eticket_rsa_kek_personalized"
            | "eticket_rsa_kek_source"
            | "eticket_rsa_kekek_source"
            | "header_kek"
            | "header_kek_source"
            | "key_area_key_application_source"
            | "key_area_key_ocean_source"
            | "key_area_key_system_source"
            | "keyblob_mac_key_source"
            | "mariko_kek"
            | "mariko_bek"
            | "master_key_source"
            | "package2_key_source"
            | "per_console_key_source"
            | "retail_specific_aes_key_source"
            | "rsa_kek_mask_0"
            | "rsa_kek_seed_3"
            | "rsa_oaep_kek_generation_source"
            | "save_mac_kek_source"
            | "save_mac_key"
            | "save_mac_key_source"
            | "save_mac_sd_card_kek_source"
            | "save_mac_sd_card_key_source"
            | "sd_card_kek"
            | "sd_card_kek_source"
            | "sd_seed"
            | "secure_boot_key"
            | "ssl_rsa_kek"
            | "ssl_rsa_kek_personalized"
            | "ssl_rsa_kek_source"
            | "ssl_rsa_kekek_source"
            | "titlekek_source"
            | "tsec_key"
            | "bis_key_0_crypt"
            | "bis_key_0_tweak"
            | "bis_key_1_crypt"
            | "bis_key_1_tweak"
            | "bis_key_2_crypt"
            | "bis_key_2_tweak"
            | "bis_key_3_crypt"
            | "bis_key_3_tweak" => 16,
            _ => Self::indexed_size(id)?,
        };
        Some(("system", size))
    }

    fn indexed_size(id: &str) -> Option<usize> {
        let (family, index) = id.rsplit_once('_')?;
        if index.len() != 2 || !index.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        match family {
            "bis_key" | "bis_key_source" => Some(32),
            "encrypted_keyblob" => Some(176),
            "keyblob" => Some(144),
            "key_area_key_application"
            | "key_area_key_ocean"
            | "key_area_key_system"
            | "keyblob_key"
            | "keyblob_key_source"
            | "keyblob_mac_key"
            | "mariko_master_kek_source"
            | "master_kek_source"
            | "master_kek"
            | "master_key"
            | "package1_kek"
            | "package1_key"
            | "package1_mac_kek"
            | "package1_mac_key"
            | "package2_key"
            | "titlekek"
            | "tsec_root_kek"
            | "tsec_root_key" => Some(16),
            _ => None,
        }
    }
}
