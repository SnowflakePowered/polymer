use mach2::loader::mach_header;
use std::{
    ffi::{CStr, c_char, c_ulong},
    ops::Range,
};

const NON_UNIQUE: usize = 1 << 63;
const DATA: [(&CStr, &CStr); 4] = [
    (c"__TEXT", c"__const"),
    (c"__DATA_CONST", c"__const"),
    (c"__DATA", c"__const"),
    (c"__DATA", c"__data"),
];

unsafe extern "C" {
    fn getsectiondata(
        header: *const mach_header,
        segment: *const c_char,
        section: *const c_char,
        size: *mut c_ulong,
    ) -> *mut u8;
}

pub(crate) struct Image {
    sections: Vec<&'static [u8]>,
    code: Range<usize>,
}

impl Image {
    pub(crate) unsafe fn at(header: usize) -> Self {
        let section = |(segment, section): (&CStr, &CStr)| -> &'static [u8] {
            let mut size = 0;
            let data = unsafe {
                getsectiondata(
                    header as *const mach_header,
                    segment.as_ptr(),
                    section.as_ptr(),
                    &mut size,
                )
            };
            match data.is_null() {
                true => &[],
                false => unsafe { std::slice::from_raw_parts(data, size as usize) },
            }
        };
        let code = section((c"__TEXT", c"__text")).as_ptr_range();
        Self {
            sections: DATA.into_iter().map(section).collect(),
            code: code.start as usize..code.end as usize,
        }
    }

    pub(crate) fn vtables(&self, type_name: &str) -> Vec<(u32, usize)> {
        let name = [type_name.as_bytes(), &[0]].concat();
        let names = self
            .sections
            .iter()
            .flat_map(|bytes| {
                bytes
                    .windows(name.len())
                    .enumerate()
                    .filter(|(_, window)| *window == name.as_slice())
                    .map(move |(offset, _)| bytes.as_ptr() as usize + offset)
            })
            .collect::<Vec<_>>();
        let Some(info) = self
            .words()
            .flatten()
            .find(|&&word| names.contains(&(word & !NON_UNIQUE)))
            .map(|word| word as *const usize as usize - size_of::<usize>())
        else {
            return Vec::new();
        };
        self.words()
            .flat_map(|words| words.windows(3))
            .filter(|words| {
                words[1] == info && (words[0] as isize) <= 0 && self.code.contains(&words[2])
            })
            .map(|words| {
                (
                    (words[0] as isize).unsigned_abs() as u32,
                    &words[2] as *const usize as usize,
                )
            })
            .collect()
    }

    fn words(&self) -> impl Iterator<Item = &'static [usize]> {
        self.sections
            .iter()
            .map(|bytes| unsafe { bytes.align_to::<usize>() }.1)
    }
}
