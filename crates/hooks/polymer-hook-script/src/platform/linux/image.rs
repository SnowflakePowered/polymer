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
    #[cfg(target_os = "android")]
    bias: usize,
    #[cfg(target_os = "android")]
    dynamic: Option<usize>,
}

/// The tables of an object's dynamic section that resolve its exports by name. Bionic leaves the
/// section's addresses as linked, so each is offset by the object's load bias.
#[cfg(target_os = "android")]
struct Exports {
    symbols: *const Symbol,
    strings: *const libc::c_char,
    hash: *const u32,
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
        let loads = headers.iter().filter(|header| {
            header.p_type == libc::PT_LOAD && header.p_flags & Self::READABLE != 0
        });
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
            #[cfg(target_os = "android")]
            bias: info.dlpi_addr as usize,
            #[cfg(target_os = "android")]
            dynamic: headers
                .iter()
                .find(|header| header.p_type == libc::PT_DYNAMIC)
                .map(|header| info.dlpi_addr as usize + header.p_vaddr as usize),
        });
        0
    }

    /// The address of the export `name`, looked up in the object's GNU hash table, as the linker
    /// would: this reaches objects of any linker namespace, which `dlsym` does not.
    #[cfg(target_os = "android")]
    pub(crate) fn exported(&self, name: &CStr) -> usize {
        self.exports()
            .and_then(|exports| unsafe { exports.find(name) })
            .map_or(0, |value| self.bias + value)
    }

    #[cfg(target_os = "android")]
    fn exports(&self) -> Option<Exports> {
        let (mut symbols, mut strings, mut hash) = (0, 0, 0);
        let mut entry = self.dynamic? as *const Dynamic;
        loop {
            let dynamic = unsafe { entry.read() };
            let value = dynamic.value as usize;
            match dynamic.tag {
                Dynamic::NULL => break,
                Dynamic::SYMTAB => symbols = value,
                Dynamic::STRTAB => strings = value,
                Dynamic::GNU_HASH => hash = value,
                _ => {}
            }
            entry = unsafe { entry.add(1) };
        }
        (symbols != 0 && strings != 0 && hash != 0).then(|| Exports {
            symbols: (self.bias + symbols) as *const _,
            strings: (self.bias + strings) as *const _,
            hash: (self.bias + hash) as *const _,
        })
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

/// `Elf64_Sym`.
#[cfg(target_os = "android")]
#[repr(C)]
struct Symbol {
    name: u32,
    info: u8,
    other: u8,
    section: u16,
    value: u64,
    size: u64,
}

/// `Elf64_Dyn`.
#[cfg(target_os = "android")]
#[repr(C)]
struct Dynamic {
    tag: i64,
    value: u64,
}

#[cfg(target_os = "android")]
impl Dynamic {
    const NULL: i64 = 0;
    const STRTAB: i64 = 5;
    const SYMTAB: i64 = 6;
    const GNU_HASH: i64 = 0x6fff_fef5;
}

#[cfg(target_os = "android")]
impl Exports {
    /// The value of the defined symbol `name`, by the GNU hash table's buckets and chains.
    unsafe fn find(&self, name: &CStr) -> Option<usize> {
        let hash = name.to_bytes().iter().fold(5381u32, |hash, byte| {
            hash.wrapping_mul(33).wrapping_add(u32::from(*byte))
        });
        let [buckets, offset, words] =
            [0, 1, 2].map(|index| unsafe { self.hash.add(index).read() });
        let bucket = unsafe { self.hash.add(4 + words as usize * 2) };
        let chain = unsafe { bucket.add(buckets as usize) };
        let mut index = unsafe { bucket.add((hash % buckets) as usize).read() };
        if index < offset {
            return None;
        }
        loop {
            let link = unsafe { chain.add((index - offset) as usize).read() };
            let symbol = unsafe { self.symbols.add(index as usize).read() };
            let named = unsafe { CStr::from_ptr(self.strings.add(symbol.name as usize)) };
            if link | 1 == hash | 1 && named == name && symbol.section != 0 {
                return Some(symbol.value as usize);
            }
            if link & 1 != 0 {
                return None;
            }
            index += 1;
        }
    }
}
