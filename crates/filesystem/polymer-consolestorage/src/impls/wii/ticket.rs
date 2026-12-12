use super::depots::wad::crypto::COMMON_KEYS;
use crate::Error;
use crate::impls::es::{SignedTicket, TicketBody, TitleKey};
use crate::keys::KeyRecord;

#[derive(Clone)]
pub struct Ticket {
    pub(crate) encrypted_title_key: [u8; 16],
    pub(crate) title_id: u64,
    pub(crate) common_key_index: u8,
    pub(crate) fakesigned: bool,
}

impl Ticket {
    pub(crate) const SYNTHESIZED_LEN: u64 = TicketBody::SIGNED_LEN;

    pub fn key_record(&self) -> Result<KeyRecord, Error> {
        let common = COMMON_KEYS
            .get(usize::from(self.common_key_index))
            .ok_or_else(|| {
                Error::Unsupported(format!(
                    "Wii common key index {} is unavailable",
                    self.common_key_index
                ))
            })?;
        let key = TitleKey::decrypt(common, self.title_id, &self.encrypted_title_key);
        Ok(KeyRecord::content(
            format!("{:016x}", self.title_id),
            key.0.to_vec(),
        ))
    }

    pub fn synthesize(title_id: u64, key: &[u8]) -> Result<Vec<u8>, Error> {
        let key = TitleKey::new(key, "Wii title key")?;
        let mut body = TicketBody::issued(
            b"Root-CA00000001-XS00000003",
            title_id,
            key.encrypt(&COMMON_KEYS[0], title_id),
        );
        body.content_access.fill(0xff);
        Ok(body.encode_signed(0x0001_0001))
    }

    pub fn parse(bytes: Vec<u8>) -> Result<Self, Error> {
        let SignedTicket {
            signature_type,
            signature,
            body,
            ..
        } = TicketBody::parse_signed(&bytes, "ticket")?;
        if body.device_id.get() != 0 {
            return Err(Error::Unsupported(
                "console-personalized Wii tickets are not supported".to_owned(),
            ));
        }
        let signature_length = match signature_type {
            0x0001_0000 => 512,
            0x0001_0001 => 256,
            0x0001_0002 => 60,
            _ => return Err(Error::malformed("ticket", "unsupported signature type")),
        };
        let signature_bytes = &signature[..signature_length];
        Ok(Self {
            encrypted_title_key: body.encrypted_title_key,
            title_id: body.title_id.get(),
            common_key_index: if body.common_key_index > 2 {
                0
            } else {
                body.common_key_index
            },
            fakesigned: signature_bytes.iter().all(|byte| *byte == 0),
        })
    }
}
