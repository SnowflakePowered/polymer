use windows::{
    Win32::{
        Foundation::GENERIC_ALL,
        Security::SECURITY_ATTRIBUTES,
        System::StationsAndDesktops::{CloseDesktop, CreateDesktopW, HDESK},
    },
    core::PCWSTR,
};

pub struct PrivateDesktop {
    pub(crate) handle: HDESK,
}

// SAFETY: A desktop handle is not thread-affine once no thread is attached to it.
unsafe impl Send for PrivateDesktop {}

impl PrivateDesktop {
    pub fn create(name: &str) -> std::io::Result<Self> {
        if name.encode_utf16().any(|unit| unit == 0) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "desktop name contains a null character",
            ));
        }
        let name = name.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: false.into(),
        };
        let handle = unsafe {
            CreateDesktopW(
                PCWSTR(name.as_ptr()),
                PCWSTR::null(),
                None,
                Default::default(),
                GENERIC_ALL.0,
                Some(&raw const attributes),
            )
        }
        .map_err(|_| std::io::Error::last_os_error())?;
        Ok(Self { handle })
    }
}

impl Drop for PrivateDesktop {
    fn drop(&mut self) {
        let _ = unsafe { CloseDesktop(self.handle) };
    }
}
