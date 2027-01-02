use super::{Edit, Error, Reader, Records};
use oxidelta::vcdiff::{
    Instruction, InstructionIterator,
    header::{FileHeader, WindowHeader},
};

impl Records {
    pub(crate) fn vcdiff(mut bytes: &[u8]) -> Result<Self, Error> {
        let invalid = |e: std::io::Error| Error::Invalid(e.to_string());
        FileHeader::decode(&mut bytes).map_err(invalid)?;
        let mut records = Self::new(crate::Format::XDELTA);
        let mut pos = 0usize;
        while let Some(header) = WindowHeader::decode(&mut bytes).map_err(invalid)? {
            let mut reader = Reader(bytes);
            records.window(&header, &mut reader, &mut pos)?;
            bytes = reader.0;
        }
        records.target = Some(pos);
        Ok(records)
    }

    fn window(
        &mut self,
        header: &WindowHeader,
        reader: &mut Reader<'_>,
        pos: &mut usize,
    ) -> Result<(), Error> {
        let start = *pos as u64;
        let mut data = Reader(reader.take(header.data_len as usize)?);
        let inst = reader.take(header.inst_len as usize)?;
        let addr = reader.take(header.addr_len as usize)?;
        let actions = InstructionIterator::new(inst, addr, header.copy_window_len);
        for action in actions {
            let edit = match action.map_err(|e| Error::Invalid(e.to_string()))? {
                Instruction::Add { len } => Edit::Bytes(data.take(len as usize)?.to_vec()),
                Instruction::Run { len } => Edit::Fill(len as usize, data.take(1)?[0]),
                Instruction::Copy { len, addr, .. } => {
                    Self::copy(header, start, addr, len as usize)?
                }
            };
            let len = edit.len();
            self.push(*pos, edit)?;
            *pos += len;
        }
        if *pos as u64 - start != header.target_window_len || !data.0.is_empty() {
            return Err(Error::Invalid("VCDIFF window length mismatch".into()));
        }
        if let Some(check) = header.adler32 {
            self.windows.push((start, header.target_window_len, check));
        }
        Ok(())
    }

    fn copy(header: &WindowHeader, start: u64, addr: u64, len: usize) -> Result<Edit, Error> {
        if addr >= header.copy_window_len {
            let offset = start
                .checked_add(addr - header.copy_window_len)
                .ok_or(Error::Limit("VCDIFF address"))?;
            return Ok(Edit::Target(offset, len));
        }
        if len as u64 > header.copy_window_len - addr {
            return Err(Error::Invalid("VCDIFF copy crosses window boundary".into()));
        }
        let offset = header.copy_window_offset + addr;
        if header.has_source() {
            Ok(Edit::Source(offset, len))
        } else if header.has_target() && offset + len as u64 <= start {
            Ok(Edit::Target(offset, len))
        } else {
            Err(Error::Invalid("invalid VCDIFF copy window".into()))
        }
    }
}
