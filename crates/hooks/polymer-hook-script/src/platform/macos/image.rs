use crate::platform::itanium::Image;
use mach2::loader::mach_header;
use std::ffi::{CStr, c_char, c_ulong};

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
}
