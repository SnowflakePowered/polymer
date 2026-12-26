use zerocopy::byteorder::little_endian::U32;
use zerocopy::{FromBytes, Immutable, KnownLayout, Unaligned};

use crate::impls::sony::save_repo::SaveSlot;
use crate::{Storage, VersionedStorage};

#[derive(FromBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
struct SlotParam {
    _status: U32,
    _title: [u8; 64],
    sub_title: [u8; 128],
    detail: [u8; 512],
    icon_path: [u8; 64],
}

pub(super) struct SaveSlots;

impl SaveSlots {
    const PATH: &str = "sce_sys/sdslot.dat";
    const MAGIC: &[u8] = b"SDSL";
    const USED: usize = 0x200;
    const COUNT: usize = 0x100;
    const SLOTS: usize = 0x400;
    const STRIDE: usize = 0x400;

    pub fn read(root: &VersionedStorage, directory: &str) -> Option<SaveSlot> {
        let bytes = root
            .read_bytes(&format!("{directory}/{}", Self::PATH))
            .ok()?;
        if !bytes.starts_with(Self::MAGIC) {
            return None;
        }
        let used = bytes.get(Self::USED..Self::USED + Self::COUNT)?;
        let slot = used.iter().position(|&flag| flag != 0)?;
        let offset = Self::SLOTS + slot * Self::STRIDE;
        let (param, _) = SlotParam::ref_from_prefix(bytes.get(offset..)?).ok()?;
        let description = [&param.sub_title[..], &param.detail[..]]
            .into_iter()
            .map(Self::text)
            .find(|text| !text.is_empty())
            .unwrap_or_default();
        let icon = Self::text(&param.icon_path)
            .strip_prefix("savedata0:")
            .map(|path| path.trim_start_matches('/'))
            .filter(|path| !path.is_empty() && !path.split('/').any(|part| part == ".."))
            .map(|path| format!("{directory}/{path}"));
        Some(SaveSlot { description, icon })
    }

    fn text(field: &[u8]) -> String {
        let end = field
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(field.len());
        String::from_utf8_lossy(&field[..end]).trim().to_owned()
    }
}
