use super::{Edit, Error, Reader, Records};
impl Records {
    pub(super) fn aps(bytes: &[u8]) -> Result<Self, Error> {
        let gba = Self::gba(Reader(&bytes[4..]));
        let n64 = bytes
            .strip_prefix(b"APS10")
            .map(|data| Self::n64(Reader(data)));
        match (gba, n64) {
            (Ok(_), Some(Ok(_))) => Err(Error::Invalid("ambiguous APS header".into())),
            (Ok(p), _) | (_, Some(Ok(p))) => Ok(p),
            _ => Err(Error::Invalid("invalid APS header or records".into())),
        }
    }

    fn n64(mut r: Reader) -> Result<Self, Error> {
        let mut p = Self::new(crate::Format::APS_N64);
        let kind = r.number(1)?;
        if kind > 1 || r.number(1)? != 0 {
            return Err(Error::Unsupported);
        }
        r.take(50)?;
        if kind == 1 {
            let order = r.number(1)?;
            if order > 1 {
                return Err(Error::Unsupported);
            }
            p.checks.push((
                0,
                if order == 1 {
                    vec![0x80, 0x37, 0x12, 0x40]
                } else {
                    vec![0x37, 0x80, 0x40, 0x12]
                },
            ));
            p.checks.push((0x3c, r.take(3)?.to_vec()));
            p.checks.push((0x10, r.take(8)?.to_vec()));
            r.take(5)?;
        }
        let size = r.number(4)?;
        p.target = Some(size);
        while !r.0.is_empty() {
            let offset = r.number(4)?;
            let len = r.number(1)?;
            let edit = if len == 0 {
                let byte = r.take(1)?[0];
                Edit::Fill(r.number(1)?, byte)
            } else {
                Edit::Bytes(r.take(len)?.to_vec())
            };
            if offset.checked_add(edit.len()).is_none_or(|end| end > size) {
                return Err(Error::Invalid("APS offset outside image".into()));
            }
            p.push(offset, edit)?;
        }
        Ok(p)
    }

    fn gba(mut r: Reader) -> Result<Self, Error> {
        let source = r.number(4)?;
        let target = r.number(4)?;
        let mut p = Self {
            source: Some(source),
            target: Some(target),
            ..Self::new(crate::Format::APS_GBA)
        };
        let mut seen = std::collections::HashSet::new();
        while !r.0.is_empty() {
            let offset = r.number(4)?;
            if offset >= source.max(target) || offset % 65536 != 0 || !seen.insert(offset) {
                return Err(Error::Invalid("invalid APS block".into()));
            }
            let a = r.number(2)? as u16;
            let b = r.number(2)? as u16;
            p.push(offset, Edit::Xor(r.take(65536)?.to_vec(), Some((a, b))))?;
        }
        Ok(p)
    }

    fn crc(bytes: &[u8]) -> u16 {
        let mut crc = 0xffffu16;
        for byte in bytes {
            crc ^= u16::from(*byte) << 8;
            for _ in 0..8 {
                crc = if crc & 0x8000 == 0 {
                    crc << 1
                } else {
                    (crc << 1) ^ 0x1021
                };
            }
        }
        crc
    }

    pub(super) fn xor(bytes: &mut [u8], mask: &[u8], before: u16, after: u16) -> Result<(), Error> {
        if Self::crc(bytes) != before {
            return Err(Error::Invalid("APS source CRC mismatch".into()));
        }
        for (b, m) in bytes.iter_mut().zip(mask) {
            *b ^= *m;
        }
        if Self::crc(bytes) != after {
            return Err(Error::Invalid("APS target CRC mismatch".into()));
        }
        Ok(())
    }
}
