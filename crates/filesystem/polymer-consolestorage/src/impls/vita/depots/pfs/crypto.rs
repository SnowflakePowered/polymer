use super::unicv::Table;
use aes::Aes128;
use aes::cipher::generic_array::GenericArray;
use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use hmac::{Hmac, Mac};
use sha1::Sha1;

/// Gamedata PFS keys derived from a title klicensee.
pub(super) struct PfsCipher {
    aes: Aes128,
    files_salt: u32,
}

impl PfsCipher {
    const CONTRACT_KEY: [u8; 16] = [
        0xE1, 0x22, 0x13, 0xB4, 0x80, 0x16, 0xB0, 0xE9, 0x9A, 0xB8, 0x1F, 0x8E, 0xC0, 0x2A, 0xD4,
        0xA2,
    ];
    const TWEAK_KEY: [u8; 20] = [
        0xE4, 0x62, 0x25, 0x8B, 0x1F, 0x31, 0x21, 0x56, 0x07, 0x45, 0xDB, 0x62, 0xB1, 0x43, 0x67,
        0x23, 0xD2, 0xBF, 0x80, 0xFE,
    ];
    const SECRET_KEY: [u8; 20] = [
        0xAF, 0xE6, 0x56, 0xBB, 0x3C, 0x17, 0x25, 0x6A, 0x3C, 0x80, 0x9F, 0x6E, 0x9B, 0xF1, 0x9F,
        0xDD, 0x5A, 0x38, 0x85, 0x43,
    ];
    const SECRET_IV: [u8; 16] = [
        0x74, 0xD2, 0x0C, 0xC3, 0x98, 0x81, 0xC2, 0x13, 0xEE, 0x77, 0x0B, 0x10, 0x10, 0xE4, 0xBE,
        0xA7,
    ];

    pub fn new(klicensee: [u8; 16], files_salt: u32) -> Self {
        let mut key = GenericArray::from(klicensee);
        Aes128::new(&Self::CONTRACT_KEY.into()).decrypt_block(&mut key);
        Self {
            aes: Aes128::new(&key),
            files_salt,
        }
    }

    pub fn mac(key: &[u8], parts: &[&[u8]]) -> [u8; 20] {
        let mut mac =
            <Hmac<Sha1> as Mac>::new_from_slice(key).expect("HMAC accepts keys of any length");
        parts.iter().for_each(|part| mac.update(part));
        mac.finalize().into_bytes().into()
    }

    fn salted(&self, key: &[u8; 20], icv_salt: u32) -> [u8; 20] {
        match self.files_salt {
            0 => Self::mac(key, &[&icv_salt.to_le_bytes()]),
            salt => Self::mac(key, &[&salt.to_le_bytes(), &icv_salt.to_le_bytes()]),
        }
    }

    fn residue(&self, chain: [u8; 16], tail: &mut [u8]) {
        let mut pad = GenericArray::from(chain);
        self.aes.encrypt_block(&mut pad);
        tail.iter_mut()
            .zip(pad)
            .for_each(|(byte, pad)| *byte ^= pad);
    }

    pub fn secret(&self, icv_salt: u32) -> [u8; 20] {
        let mut secret = self.salted(&Self::SECRET_KEY, icv_salt);
        let (block, tail) = secret.split_at_mut(16);
        let mut chain = GenericArray::from(Self::SECRET_IV);
        chain
            .iter_mut()
            .zip(block.iter())
            .for_each(|(chain, byte)| *chain ^= byte);
        self.aes.encrypt_block(&mut chain);
        block.copy_from_slice(&chain);
        self.residue(chain.into(), tail);
        secret
    }

    pub fn tweak(&self, table: &Table, icv_salt: u32) -> [u8; 16] {
        let digest = match table.version {
            1 => self.salted(&Self::TWEAK_KEY, icv_salt),
            _ => Self::mac(&Self::TWEAK_KEY, &[&table.seed]),
        };
        let mut tweak = [0; 16];
        tweak.copy_from_slice(&digest[..16]);
        tweak
    }

    pub fn verify(secret: &[u8; 20], sector: u32, data: &[u8], expected: &[u8]) -> bool {
        let key = Self::mac(secret, &[&sector.to_le_bytes()]);
        Self::mac(&key, &[data]) == expected
    }

    pub fn decrypt(&self, tweak: &[u8; 16], offset: u64, data: &mut [u8]) {
        let mut chain = *tweak;
        chain
            .iter_mut()
            .zip(offset.to_le_bytes())
            .for_each(|(chain, byte)| *chain ^= byte);
        let (blocks, tail) = data.as_chunks_mut::<16>();
        for block in blocks {
            let ciphertext = *block;
            self.aes.decrypt_block(block.into());
            *block = (u128::from_ne_bytes(*block) ^ u128::from_ne_bytes(chain)).to_ne_bytes();
            chain = ciphertext;
        }
        if !tail.is_empty() {
            self.residue(chain, tail);
        }
    }
}
