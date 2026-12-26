//! Lifecycle backend for the ELF imports of loaded shared objects.
use crate::{TerminalCallable, TerminalDetour, TerminalLifecycle};
use parking_lot::Mutex;
use std::{
    ffi::{CStr, c_char, c_int, c_void},
    mem,
    ops::Range,
    ptr::NonNull,
};

/// Rebinds every import slot of a targeted object that resolves to `original`.
///
/// Android binds imports when an object is loaded, so a `JUMP_SLOT`, `GLOB_DAT`
/// or `ABS64` slot that holds `original` is a call or reference to it, whatever
/// alias the object imported it under.
pub struct ImportDetour<F> {
    original: F,
    replacement: F,
}

impl<F: Copy> ImportDetour<F> {
    /// Resolves an exported function from the global symbol scope.
    ///
    /// # Safety
    /// `F` must be a function pointer type matching the export's ABI.
    pub unsafe fn symbol(name: &CStr) -> F {
        let address = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
        assert!(!address.is_null(), "{name:?} is not exported");
        assert_eq!(mem::size_of::<F>(), mem::size_of::<*mut c_void>());
        unsafe { mem::transmute_copy(&address) }
    }

    fn address(function: &F) -> usize {
        unsafe { mem::transmute_copy(function) }
    }
}

impl<F: Copy + Send + Sync + 'static> TerminalLifecycle for ImportDetour<F> {
    fn enable(&self) -> Result<(), i32> {
        ImportTable::redirect(
            Self::address(&self.original),
            Self::address(&self.replacement),
        );
        Ok(())
    }
    fn disable(&self) -> Result<(), i32> {
        ImportTable::restore(
            Self::address(&self.original),
            Self::address(&self.replacement),
        );
        Ok(())
    }
}

impl<F: Copy + Send + Sync + 'static> TerminalCallable for ImportDetour<F> {
    type Function = F;
    fn terminal_callable(&self) -> F {
        self.original
    }
}

impl<F: Copy + Send + Sync + 'static> TerminalDetour<F> for ImportDetour<F> {
    fn create(original: F, replacement: F) -> Self {
        Self {
            original,
            replacement,
        }
    }
}

type DlopenExt = unsafe extern "C" fn(*const c_char, c_int, *const c_void) -> *mut c_void;

/// Process-wide set of redirected functions and of the objects whose imports
/// are rewritten. Passes over the loaded objects run on a copy, outside the
/// lock: the linker holds its own lock while it runs a library's constructors,
/// which may load more.
#[derive(Clone)]
pub struct ImportTable {
    redirects: Vec<(usize, usize)>,
    objects: Vec<String>,
    loader: Option<DlopenExt>,
    loaded: Vec<(String, usize)>,
}

static TABLE: Mutex<ImportTable> = Mutex::new(ImportTable {
    redirects: Vec::new(),
    objects: Vec::new(),
    loader: None,
    loaded: Vec::new(),
});

impl ImportTable {
    /// Rewrites the imports of every loaded or later loaded object whose path
    /// contains `fragment`.
    pub fn target(fragment: &str) {
        let table = {
            let mut table = TABLE.lock();
            if !table.objects.iter().any(|object| object == fragment) {
                table.objects.push(fragment.to_owned());
            }
            table.follow_loads();
            table.clone()
        };
        table.apply(Self::redirected);
    }

    fn redirected(slot: usize, redirects: &[(usize, usize)]) -> Option<usize> {
        redirects
            .iter()
            .find(|(original, _)| *original == slot)
            .map(|(_, replacement)| *replacement)
    }

    fn redirect(original: usize, replacement: usize) {
        let table = {
            let mut table = TABLE.lock();
            table
                .redirects
                .retain(|(existing, _)| *existing != original);
            table.redirects.push((original, replacement));
            table.follow_loads();
            table.clone()
        };
        table.apply(|slot, _| (slot == original).then_some(replacement));
    }

    fn restore(original: usize, replacement: usize) {
        let table = {
            let mut table = TABLE.lock();
            table
                .redirects
                .retain(|(existing, _)| *existing != original);
            table.clone()
        };
        table.apply(|slot, _| (slot == replacement).then_some(original));
    }

    fn follow_loads(&mut self) {
        if self.loader.is_some() {
            return;
        }
        let loader: DlopenExt = unsafe { ImportDetour::symbol(c"android_dlopen_ext") };
        self.loader = Some(loader);
        self.redirects
            .push((loader as usize, Self::load as DlopenExt as usize));
        self.objects.push("/libnativeloader.so".to_owned());
    }

    unsafe extern "C" fn load(
        path: *const c_char,
        flags: c_int,
        info: *const c_void,
    ) -> *mut c_void {
        let loader = TABLE
            .lock()
            .loader
            .expect("loads are followed once redirected");
        let handle = unsafe { loader(path, flags, info) };
        if !handle.is_null() {
            let table = {
                let mut table = TABLE.lock();
                if !path.is_null() {
                    table.loaded.push((
                        unsafe { CStr::from_ptr(path) }
                            .to_string_lossy()
                            .into_owned(),
                        handle as usize,
                    ));
                }
                table.clone()
            };
            table.apply(Self::redirected);
        }
        handle
    }

    /// The address of `name` in a library loaded since loads were followed,
    /// whose path contains `fragment`. A handle reaches the library whatever
    /// linker namespace it was loaded into.
    pub fn exported(fragment: &str, name: &CStr) -> Option<NonNull<c_void>> {
        let table = TABLE.lock();
        let (_, handle) = table
            .loaded
            .iter()
            .rev()
            .find(|(path, _)| path.contains(fragment))?;
        NonNull::new(unsafe { libc::dlsym(*handle as *mut c_void, name.as_ptr()) })
    }

    /// The address the import `name` of the loaded object whose path contains `fragment` is bound to.
    pub fn bound(fragment: &str, name: &CStr) -> Option<NonNull<c_void>> {
        let mut search = Search {
            fragment,
            name,
            found: None,
        };
        unsafe { libc::dl_iterate_phdr(Some(Search::visit), (&raw mut search).cast()) };
        search.found
    }

    fn apply(&self, rebind: impl Fn(usize, &[(usize, usize)]) -> Option<usize>) {
        let own = Self::own_base();
        let mut pass = Pass {
            table: self,
            own,
            page: unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize,
            rebind: &rebind,
        };
        unsafe { libc::dl_iterate_phdr(Some(Pass::visit), (&raw mut pass).cast()) };
    }

    fn own_base() -> usize {
        let mut info: libc::Dl_info = unsafe { mem::zeroed() };
        unsafe { libc::dladdr(Self::own_base as *const c_void, &mut info) };
        info.dli_fbase as usize
    }
}

struct Pass<'a> {
    table: &'a ImportTable,
    own: usize,
    page: usize,
    rebind: &'a dyn Fn(usize, &[(usize, usize)]) -> Option<usize>,
}

impl Pass<'_> {
    unsafe extern "C" fn visit(
        info: *mut libc::dl_phdr_info,
        _size: usize,
        pass: *mut c_void,
    ) -> c_int {
        let info = unsafe { &*info };
        let pass = unsafe { &*pass.cast::<Pass<'_>>() };
        if info.dlpi_name.is_null() {
            return 0;
        }
        let name = unsafe { CStr::from_ptr(info.dlpi_name) }.to_string_lossy();
        if !pass
            .table
            .objects
            .iter()
            .any(|fragment| name.contains(fragment.as_str()))
        {
            return 0;
        }
        let headers = unsafe { std::slice::from_raw_parts(info.dlpi_phdr, info.dlpi_phnum.into()) };
        let bias = info.dlpi_addr as usize;
        let first = headers
            .iter()
            .filter(|header| header.p_type == libc::PT_LOAD)
            .map(|header| header.p_vaddr as usize & !(pass.page - 1))
            .min();
        if first.map(|offset| bias + offset) == Some(pass.own) {
            return 0;
        }
        let Some(object) = Object::parse(bias, headers) else {
            return 0;
        };
        for (slot, _) in object.imports() {
            let Some(value) = (pass.rebind)(unsafe { slot.read() }, &pass.table.redirects) else {
                continue;
            };
            unsafe { Self::write(slot, value, pass.page, object.relro.as_ref()) };
        }
        0
    }

    /// Writes `value` to `slot`, leaving the slot as it is when its page cannot be made writable.
    unsafe fn write(slot: *mut usize, value: usize, size: usize, relro: Option<&Range<usize>>) {
        let page = (slot as usize & !(size - 1)) as *mut c_void;
        if unsafe { libc::mprotect(page, size, libc::PROT_READ | libc::PROT_WRITE) } != 0 {
            return;
        }
        unsafe { slot.write(value) };
        if relro.is_some_and(|range| range.contains(&(slot as usize))) {
            unsafe { libc::mprotect(page, size, libc::PROT_READ) };
        }
    }
}

struct Search<'a> {
    fragment: &'a str,
    name: &'a CStr,
    found: Option<NonNull<c_void>>,
}

impl Search<'_> {
    unsafe extern "C" fn visit(
        info: *mut libc::dl_phdr_info,
        _size: usize,
        search: *mut c_void,
    ) -> c_int {
        let info = unsafe { &*info };
        let search = unsafe { &mut *search.cast::<Search<'_>>() };
        if info.dlpi_name.is_null()
            || !unsafe { CStr::from_ptr(info.dlpi_name) }
                .to_string_lossy()
                .contains(search.fragment)
        {
            return 0;
        }
        let headers = unsafe { std::slice::from_raw_parts(info.dlpi_phdr, info.dlpi_phnum.into()) };
        search.found = Object::parse(info.dlpi_addr as usize, headers).and_then(|object| {
            object
                .imports()
                .find(|(_, symbol)| unsafe { object.name(*symbol) } == search.name)
                .and_then(|(slot, _)| NonNull::new(unsafe { slot.read() } as *mut c_void))
        });
        search.found.is_some().into()
    }
}

/// The dynamic section of a loaded object.
struct Object {
    bias: usize,
    relro: Option<Range<usize>>,
    relocations: [&'static [Relocation]; 2],
    symbols: *const Symbol,
    strings: *const c_char,
}

impl Object {
    fn parse(bias: usize, headers: &[libc::Elf64_Phdr]) -> Option<Self> {
        let relro = headers
            .iter()
            .find(|header| header.p_type == libc::PT_GNU_RELRO)
            .map(|header| {
                bias + header.p_vaddr as usize..bias + (header.p_vaddr + header.p_memsz) as usize
            });
        let dynamic = headers
            .iter()
            .find(|header| header.p_type == libc::PT_DYNAMIC)?;
        let mut entry = (bias + dynamic.p_vaddr as usize) as *const Dynamic;
        let (mut jmprel, mut jmprel_size, mut rela, mut rela_size) = (0, 0, 0, 0);
        let (mut symbols, mut strings) = (0, 0);
        loop {
            let dynamic = unsafe { &*entry };
            let value = dynamic.value as usize;
            match dynamic.tag {
                DT_NULL => break,
                DT_JMPREL => jmprel = bias + value,
                DT_PLTRELSZ => jmprel_size = value,
                DT_RELA => rela = bias + value,
                DT_RELASZ => rela_size = value,
                DT_SYMTAB => symbols = bias + value,
                DT_STRTAB => strings = bias + value,
                _ => {}
            }
            entry = unsafe { entry.add(1) };
        }
        let relocations = [(jmprel, jmprel_size), (rela, rela_size)].map(|(table, size)| {
            if table == 0 {
                return &[][..];
            }
            unsafe {
                std::slice::from_raw_parts(
                    table as *const Relocation,
                    size / mem::size_of::<Relocation>(),
                )
            }
        });
        Some(Self {
            bias,
            relro,
            relocations,
            symbols: symbols as *const Symbol,
            strings: strings as *const c_char,
        })
    }

    /// Every slot the object binds to an address, with the index of its symbol.
    fn imports(&self) -> impl Iterator<Item = (*mut usize, usize)> {
        self.relocations
            .iter()
            .copied()
            .flatten()
            .filter(|relocation| {
                matches!(
                    (relocation.info & 0xffff_ffff) as u32,
                    R_AARCH64_ABS64 | R_AARCH64_GLOB_DAT | R_AARCH64_JUMP_SLOT
                )
            })
            .map(|relocation| {
                (
                    (self.bias + relocation.offset as usize) as *mut usize,
                    (relocation.info >> 32) as usize,
                )
            })
    }

    unsafe fn name(&self, symbol: usize) -> &CStr {
        unsafe { CStr::from_ptr(self.strings.add((*self.symbols.add(symbol)).name as usize)) }
    }
}

#[repr(C)]
struct Dynamic {
    tag: i64,
    value: u64,
}

#[repr(C)]
struct Relocation {
    offset: u64,
    info: u64,
    addend: i64,
}

#[repr(C)]
struct Symbol {
    name: u32,
    info: u8,
    other: u8,
    section: u16,
    value: u64,
    size: u64,
}

const DT_NULL: i64 = 0;
const DT_PLTRELSZ: i64 = 2;
const DT_STRTAB: i64 = 5;
const DT_SYMTAB: i64 = 6;
const DT_RELA: i64 = 7;
const DT_RELASZ: i64 = 8;
const DT_JMPREL: i64 = 23;

const R_AARCH64_ABS64: u32 = 257;
const R_AARCH64_GLOB_DAT: u32 = 1025;
const R_AARCH64_JUMP_SLOT: u32 = 1026;
