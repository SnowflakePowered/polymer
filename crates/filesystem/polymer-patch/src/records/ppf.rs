use super::{Edit, Error, Reader, Records};
impl Records {
    pub(super) fn ppf(mut r: Reader) -> Result<Self, Error> {
        let version = match r.take(6)? {
            b"PPF10\0" => 1,
            b"PPF20\x01" => 2,
            b"PPF30\x02" => 3,
            _ => return Err(Error::Unsupported),
        };
        r.take(50)?;
        let mut p = Self::new(crate::Format::PPF);
        let mut undo = false;
        if version == 2 {
            p.source = Some(r.number(4)?);
            p.checks.push((0x9320, r.take(1024)?.to_vec()));
        } else if version == 3 {
            let flags = r.take(4)?;
            if flags[..3].iter().any(|&x| x > 1) {
                return Err(Error::Invalid("invalid PPF flags".into()));
            }
            undo = flags[2] != 0;
            if flags[1] != 0 {
                p.checks.push((
                    if flags[0] == 0 { 0x9320 } else { 0x80a0 },
                    r.take(1024)?.to_vec(),
                ));
            }
        }
        while !r.0.is_empty() {
            if let Some(diz) = r.0.strip_prefix(b"@BEGIN_FILE_ID.DIZ") {
                Self::trailer(diz, version)?;
                break;
            }
            let off = r.number(if version == 3 { 8 } else { 4 })?;
            let n = r.number(1)?;
            p.push(off, Edit::Bytes(r.take(n)?.to_vec()))?;
            if undo {
                r.take(n)?;
            }
        }
        Ok(p)
    }
    fn trailer(data: &[u8], version: u8) -> Result<(), Error> {
        let width = if version == 2 { 4 } else { 2 };
        let (body, len) = data
            .split_at_checked(data.len().saturating_sub(width))
            .ok_or(Error::Unsupported)?;
        let text = body
            .strip_suffix(b"@END_FILE_ID.DIZ")
            .ok_or_else(|| Error::Invalid("bad PPF trailer".into()))?;
        if version == 1 || text.len() > 3072 || Reader(len).number(width)? != text.len() {
            return Err(Error::Invalid("invalid FILE_ID.DIZ length".into()));
        }
        Ok(())
    }
}
