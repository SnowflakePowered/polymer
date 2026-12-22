use crate::platform::itanium::Image;
use std::{
    ffi::{CStr, OsStr, c_int, c_void},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
};

pub(crate) struct Object {
    pub(crate) base: usize,
    pub(crate) path: PathBuf,
    segments: Vec<(&'static [u8], bool)>,
}

impl Object {
    const EXECUTABLE: u32 = 1;
    const READABLE: u32 = 4;

    pub(crate) fn loaded() -> Vec<Self> {
        let mut objects = Vec::<Self>::new();
        unsafe { libc::dl_iterate_phdr(Some(Self::visit), (&raw mut objects).cast()) };
        objects
    }

    unsafe extern "C" fn visit(
        info: *mut libc::dl_phdr_info,
        _size: usize,
        objects: *mut c_void,
    ) -> c_int {
        let info = unsafe { &*info };
        let objects = unsafe { &mut *objects.cast::<Vec<Self>>() };
        let headers = unsafe { std::slice::from_raw_parts(info.dlpi_phdr, info.dlpi_phnum.into()) };
        let loads = headers
            .iter()
            .filter(|header| header.p_type == libc::PT_LOAD && header.p_flags & Self::READABLE != 0);
        let segments = loads
            .clone()
            .map(|header| {
                let start = info.dlpi_addr as usize + header.p_vaddr as usize;
                let bytes = unsafe {
                    std::slice::from_raw_parts(start as *const u8, header.p_memsz as usize)
                };
                (bytes, header.p_flags & Self::EXECUTABLE != 0)
            })
            .collect();
        let base = loads
            .map(|header| header.p_vaddr as usize & !0xFFF)
            .min()
            .map_or(0, |offset| info.dlpi_addr as usize + offset);
        let path = match info.dlpi_name.is_null() {
            true => PathBuf::new(),
            false => PathBuf::from(OsStr::from_bytes(
                unsafe { CStr::from_ptr(info.dlpi_name) }.to_bytes(),
            )),
        };
        objects.push(Self {
            base,
            path,
            segments,
        });
        0
    }

    pub(crate) fn image(&self) -> Image {
        let code = self
            .segments
            .iter()
            .find(|(_, executable)| *executable)
            .map_or(0..0, |(bytes, _)| {
                let range = bytes.as_ptr_range();
                range.start as usize..range.end as usize
            });
        Image {
            sections: self.segments.iter().map(|(bytes, _)| *bytes).collect(),
            code,
        }
    }
}
