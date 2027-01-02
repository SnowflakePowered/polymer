use super::{Edit, Error, Records};
use crate::Format;
use formatkit_patch::{
    bps::{BpsAction, BpsPatch},
    ups::UpsPatch,
};

impl TryFrom<BpsPatch> for Records {
    type Error = Error;

    fn try_from(patch: BpsPatch) -> Result<Self, Error> {
        let mut records = Self::new(Format::BPS);
        records.source = Some(patch.source_size);
        records.target = Some(patch.target_size);
        let mut output = 0usize;
        let mut source = 0u64;
        let mut target = 0u64;
        for action in patch.actions {
            let edit = match action {
                BpsAction::SourceRead { length } => {
                    output = output
                        .checked_add(length)
                        .filter(|end| *end <= patch.source_size)
                        .ok_or(Error::Limit("BPS source read"))?;
                    continue;
                }
                BpsAction::TargetRead { bytes } => Edit::Bytes(bytes),
                BpsAction::SourceCopy { length, delta } => {
                    Edit::Source(Self::advance(&mut source, delta, length)?, length)
                }
                BpsAction::TargetCopy { length, delta } => {
                    Edit::Target(Self::advance(&mut target, delta, length)?, length)
                }
            };
            let len = edit.len();
            records.push(output, edit)?;
            output += len;
        }
        if output != patch.target_size {
            return Err(Error::Invalid("BPS target size mismatch".into()));
        }
        Ok(records)
    }
}

impl Records {
    fn advance(cursor: &mut u64, delta: i64, length: usize) -> Result<u64, Error> {
        let start = cursor
            .checked_add_signed(delta)
            .ok_or(Error::Limit("copy offset"))?;
        *cursor = start
            .checked_add(length as u64)
            .ok_or(Error::Limit("copy length"))?;
        Ok(start)
    }
}

impl TryFrom<UpsPatch> for Records {
    type Error = Error;

    fn try_from(patch: UpsPatch) -> Result<Self, Error> {
        let mut records = Self::new(Format::UPS);
        records.source = Some(patch.source_size);
        records.target = Some(patch.target_size);
        let mut offset = 0u64;
        for chunk in patch.chunks {
            let start = offset
                .checked_add(chunk.offset_delta)
                .ok_or(Error::Limit("UPS offset"))?;
            offset = start
                .checked_add(chunk.xor_bytes.len() as u64 + 1)
                .ok_or(Error::Limit("UPS length"))?;
            if start < patch.target_size as u64 && !chunk.xor_bytes.is_empty() {
                records.push(start as usize, Edit::Xor(chunk.xor_bytes, None))?;
            }
        }
        Ok(records)
    }
}
