use super::{CiaDepot, ncch::NcchHeader};
use crate::Storage;
use std::io::{Read, Seek, SeekFrom};

impl CiaDepot {
    pub(crate) fn program(storage: &dyn Storage, title: u64) -> Result<Vec<u8>, String> {
        for id in [title | 0x0000000E00000000, title] {
            let root = Self::component(id).root;
            if !storage.exists(&root) {
                continue;
            }
            let files = storage.read_dir(&root, false).map_err(|e| e.to_string())?;
            for entry in files.filter(|file| file.path.ends_with(".app")) {
                let mut file = storage.open_read(&entry.path).map_err(|e| e.to_string())?;
                let Some(code) =
                    NcchHeader::exefs_file(&mut file, 0, entry.metadata.len, *b".code\0\0\0")
                        .map_err(|e| e.to_string())?
                else {
                    continue;
                };
                let mut flags = [0u8];
                file.seek(SeekFrom::Start(0x20d))
                    .and_then(|_| file.read_exact(&mut flags))
                    .map_err(|e| e.to_string())?;
                return if flags[0] & 1 == 0 {
                    Ok(code)
                } else {
                    Self::expand(code).ok_or_else(|| "invalid compressed 3DS executable".into())
                };
            }
        }
        Err("This executable patch requires an installed 3DS application or update".into())
    }

    fn expand(mut code: Vec<u8>) -> Option<Vec<u8>> {
        let len = code.len();
        let footer = code.get(len.checked_sub(8)?..)?;
        let span = u32::from_le_bytes(footer[..4].try_into().ok()?) as usize;
        let header = span >> 24;
        if header < 8 {
            return None;
        }
        let start = len.checked_sub(span & 0xffffff)?;
        let mut input = len.checked_sub(header)?;
        let mut output =
            len.checked_add(u32::from_le_bytes(footer[4..].try_into().ok()?) as usize)?;
        if output > 64 * 1024 * 1024 || input < start {
            return None;
        }
        code.resize(output, 0);
        while input > start {
            input -= 1;
            let flags = code[input];
            for bit in (0..8).rev() {
                if input == start {
                    break;
                }
                if flags & (1 << bit) == 0 {
                    input -= 1;
                    output = output.checked_sub(1)?;
                    if output < input {
                        return None;
                    }
                    code[output] = code[input];
                } else {
                    input = input.checked_sub(2).filter(|i| *i >= start)?;
                    let pair = u16::from_le_bytes([code[input], code[input + 1]]) as usize;
                    let distance = (pair & 0xfff) + 2;
                    for _ in 0..(pair >> 12) + 3 {
                        output = output.checked_sub(1)?;
                        if output < input {
                            return None;
                        }
                        code[output] = *code.get(output + distance)?;
                    }
                }
            }
        }
        (output == start).then_some(code)
    }
}
