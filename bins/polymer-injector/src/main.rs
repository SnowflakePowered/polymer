#[cfg(not(windows))]
compile_error!("polymer-injector is only supported on Windows");

use clap::Parser;
use std::{
    ffi::{CStr, CString, c_void},
    mem,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::{FreeLibrary, HMODULE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
    System::{
        Diagnostics::{
            Debug::WriteProcessMemory,
            ToolHelp::{
                CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW,
                TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32,
            },
        },
        LibraryLoader::{
            DONT_RESOLVE_DLL_REFERENCES, GetModuleHandleW, GetProcAddress, LoadLibraryExW,
        },
        Memory::{
            MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAllocEx, VirtualFreeEx,
        },
        Threading::{
            CreateRemoteThread, GetExitCodeThread, INFINITE, OpenProcess, PROCESS_CREATE_THREAD,
            PROCESS_QUERY_INFORMATION, PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE,
            WaitForSingleObject,
        },
    },
};

struct Library {
    path: PathBuf,
    export: CString,
}

#[derive(Debug, Parser)]
#[command(name = "polymer-injector", version, about)]
struct Options {
    /// Process ID of the suspended target.
    #[arg(long)]
    pid: u32,

    /// DLL to inject. May be repeated.
    #[arg(long, required = true)]
    library: Vec<PathBuf>,

    /// Installer export corresponding to each --library.
    #[arg(long, required = true)]
    export: Vec<String>,
}

fn main() {
    tracing_subscriber::fmt::init();
    if let Err(error) = run(Options::parse()) {
        tracing::error!("polymer-injector: {error}");
        std::process::exit(1);
    }
}

fn run(options: Options) -> Result<(), Box<dyn std::error::Error>> {
    let libraries = options.libraries()?;
    let process = RemoteProcess::open(options.pid)?;
    for library in libraries {
        process.inject(&library)?;
    }
    Ok(())
}

impl Options {
    fn libraries(&self) -> Result<Vec<Library>, Box<dyn std::error::Error>> {
        if self.library.len() != self.export.len() {
            return Err(format!(
                "received {} --library arguments but {} --export arguments",
                self.library.len(),
                self.export.len()
            )
            .into());
        }
        self.library
            .iter()
            .cloned()
            .zip(&self.export)
            .map(|(path, export)| {
                Ok(Library {
                    path,
                    export: CString::new(export.as_bytes())?,
                })
            })
            .collect()
    }
}

struct RemoteProcess {
    handle: OwnedHandle,
    id: u32,
}

struct RemoteAllocation<'a> {
    process: &'a RemoteProcess,
    address: *mut c_void,
}

struct RemoteThread(OwnedHandle);

struct LocalModule(HMODULE);

impl RemoteProcess {
    fn open(id: u32) -> std::io::Result<Self> {
        let handle = unsafe {
            OpenProcess(
                PROCESS_CREATE_THREAD
                    | PROCESS_QUERY_INFORMATION
                    | PROCESS_VM_OPERATION
                    | PROCESS_VM_READ
                    | PROCESS_VM_WRITE,
                0,
                id,
            )
        };
        if handle.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Self {
            handle: unsafe { OwnedHandle::from_raw_handle(handle) },
            id,
        })
    }

    fn inject(&self, library: &Library) -> std::io::Result<()> {
        let wide = library
            .path
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let remote_path = RemoteAllocation::write(self, &wide)?;
        let kernel_name = "kernel32.dll\0".encode_utf16().collect::<Vec<_>>();
        let kernel = unsafe { GetModuleHandleW(kernel_name.as_ptr()) };
        if kernel.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let load_library = unsafe { GetProcAddress(kernel, c"LoadLibraryW".as_ptr().cast()) }
            .ok_or_else(std::io::Error::last_os_error)?;
        // The thread exit value is only a DWORD and cannot reliably carry a
        // 64-bit HMODULE. Confirm the load through the target's module list.
        self.spawn(load_library as *const (), remote_path.address)?
            .wait()?;

        let remote_module = self.find_module(&library.path)?;
        let export_offset = {
            let local_module = LocalModule::load(&wide)?;
            local_module.export(&library.export)? - local_module.0 as usize
        };
        let remote_export = (remote_module + export_offset) as *const ();
        let install_result = self.spawn(remote_export, std::ptr::null_mut())?.wait()?;
        if install_result != 0 {
            return Err(std::io::Error::other(format!(
                "remote hook installer returned HRESULT {install_result:#x}"
            )));
        }
        Ok(())
    }

    fn spawn(&self, start: *const (), parameter: *mut c_void) -> std::io::Result<RemoteThread> {
        let thread = unsafe {
            CreateRemoteThread(
                self.handle.as_raw_handle(),
                std::ptr::null(),
                0,
                Some(std::mem::transmute::<
                    *const (),
                    unsafe extern "system" fn(*mut c_void) -> u32,
                >(start)),
                parameter,
                0,
                std::ptr::null_mut(),
            )
        };
        if thread.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        Ok(RemoteThread(unsafe {
            OwnedHandle::from_raw_handle(thread)
        }))
    }

    fn find_module(&self, library: &Path) -> std::io::Result<usize> {
        let expected = library
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid DLL name")
            })?;
        let snapshot = self.module_snapshot()?;
        let mut entry = MODULEENTRY32W {
            dwSize: mem::size_of::<MODULEENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = unsafe { Module32FirstW(snapshot.as_raw_handle(), &mut entry) } != 0;
        while more {
            let length = entry
                .szModule
                .iter()
                .position(|unit| *unit == 0)
                .unwrap_or(entry.szModule.len());
            if String::from_utf16_lossy(&entry.szModule[..length]).eq_ignore_ascii_case(expected) {
                return Ok(entry.modBaseAddr as usize);
            }
            more = unsafe { Module32NextW(snapshot.as_raw_handle(), &mut entry) } != 0;
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "injected DLL was not present in target module list",
        ))
    }

    fn module_snapshot(&self) -> std::io::Result<OwnedHandle> {
        let mut retries = 0;
        loop {
            let snapshot = unsafe {
                CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, self.id)
            };
            if snapshot != INVALID_HANDLE_VALUE {
                return Ok(unsafe { OwnedHandle::from_raw_handle(snapshot) });
            }
            let error = std::io::Error::last_os_error();
            if !matches!(error.raw_os_error(), Some(24 | 299)) {
                return Err(error);
            }
            retries += 1;
            if retries == 250 {
                return Err(error);
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}

impl<'a> RemoteAllocation<'a> {
    fn write(process: &'a RemoteProcess, data: &[u16]) -> std::io::Result<Self> {
        let bytes = mem::size_of_val(data);
        let address = unsafe {
            VirtualAllocEx(
                process.handle.as_raw_handle(),
                std::ptr::null(),
                bytes,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_READWRITE,
            )
        };
        if address.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let allocation = Self { process, address };
        let mut written = 0;
        if unsafe {
            WriteProcessMemory(
                process.handle.as_raw_handle(),
                address,
                data.as_ptr().cast(),
                bytes,
                &mut written,
            )
        } == 0
            || written != bytes
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok(allocation)
    }
}

impl Drop for RemoteAllocation<'_> {
    fn drop(&mut self) {
        unsafe {
            VirtualFreeEx(
                self.process.handle.as_raw_handle(),
                self.address,
                0,
                MEM_RELEASE,
            )
        };
    }
}

impl RemoteThread {
    fn wait(self) -> std::io::Result<u32> {
        if unsafe { WaitForSingleObject(self.0.as_raw_handle(), INFINITE) } != WAIT_OBJECT_0 {
            return Err(std::io::Error::last_os_error());
        }
        let mut exit_code = 0;
        if unsafe { GetExitCodeThread(self.0.as_raw_handle(), &mut exit_code) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(exit_code)
    }
}

impl LocalModule {
    fn load(path: &[u16]) -> std::io::Result<Self> {
        let module = unsafe {
            LoadLibraryExW(
                path.as_ptr(),
                std::ptr::null_mut(),
                DONT_RESOLVE_DLL_REFERENCES,
            )
        };
        if module.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Self(module))
    }

    fn export(&self, name: &CStr) -> std::io::Result<usize> {
        unsafe { GetProcAddress(self.0, name.as_ptr().cast()) }
            .map(|export| export as usize)
            .ok_or_else(std::io::Error::last_os_error)
    }
}

impl Drop for LocalModule {
    fn drop(&mut self) {
        unsafe { FreeLibrary(self.0) };
    }
}
