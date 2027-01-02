use super::Error;
use oxidelta::vcdiff::header::{
    FileHeader, HARD_MAX_WINSIZE, VCD_APPHEADER, VCD_SECONDARY, WindowHeader,
};

pub(super) struct Decoder(pub Vec<u8>);
impl Decoder {
    pub fn validate(mut bytes: &[u8]) -> Result<(), Error> {
        let invalid = |e: std::io::Error| Error::Invalid(e.to_string());
        let flags = *bytes
            .get(4)
            .ok_or_else(|| Error::Invalid("short VCDIFF header".into()))?;
        if flags & VCD_APPHEADER != 0 {
            let mut data = bytes
                .get(5 + usize::from(flags & VCD_SECONDARY != 0)..)
                .ok_or(Error::Unsupported)?;
            let len = oxidelta::vcdiff::varint::stream_read_usize(&mut data).map_err(invalid)?;
            if len > data.len() {
                return Err(Error::Limit("application header"));
            }
        }
        FileHeader::decode(&mut bytes).map_err(invalid)?;
        let mut count = 0;
        while let Some(w) = WindowHeader::decode(&mut bytes).map_err(invalid)? {
            if w.del_ind != 0 {
                return Err(Error::Invalid(
                    "secondary-compressed VCDIFF sections are unsupported".into(),
                ));
            }
            let len = w
                .data_len
                .checked_add(w.addr_len)
                .and_then(|v| v.checked_add(w.inst_len))
                .ok_or(Error::Limit("VCDIFF sections"))?;
            if len > bytes.len() as u64
                || w.copy_window_len > HARD_MAX_WINSIZE
                || w.target_window_len > HARD_MAX_WINSIZE
                || w.copy_window_offset
                    .checked_add(w.copy_window_len)
                    .is_none()
            {
                return Err(Error::Limit("VCDIFF window"));
            }
            bytes = &bytes[len as usize..];
            count += 1;
            if count > crate::Format::MAX_ACTIONS {
                return Err(Error::Limit("VCDIFF windows"));
            }
        }
        if count == 0 {
            return Err(Error::Invalid("missing VCDIFF window".into()));
        }
        Ok(())
    }
}

impl crate::PatchFormat for Decoder {
    fn format(&self) -> crate::Format {
        crate::Format::XDELTA
    }
    fn into_records(self: Box<Self>) -> Result<crate::Records, Error> {
        crate::Records::vcdiff(&self.0)
    }
}
