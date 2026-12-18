#[cfg(target_os = "linux")]
use polymer_os_linux::NativeWindow;
#[cfg(windows)]
use polymer_os_windows::NativeWindow;

/// Native window metadata collection, separate from computational assignment.
pub struct ProducerWindows;

impl ProducerWindows {
    #[cfg(target_os = "linux")]
    pub fn client_extent(window: NativeWindow) -> std::io::Result<crate::Extent2D> {
        window
            .client_size()
            .filter(|&(width, height)| width > 0 && height > 0)
            .map(|(width, height)| crate::Extent2D { width, height })
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
    }

    #[cfg(windows)]
    pub fn client_extent(window: NativeWindow) -> windows::core::Result<crate::Extent2D> {
        use windows::Win32::{
            Foundation::{E_INVALIDARG, HWND, RECT},
            UI::WindowsAndMessaging::GetClientRect,
        };
        let mut rect = RECT::default();
        unsafe {
            GetClientRect(HWND(window.0 as *mut _), &mut rect)?;
        }
        if rect.right <= rect.left || rect.bottom <= rect.top {
            return Err(windows::core::Error::from_hresult(E_INVALIDARG));
        }
        Ok(crate::Extent2D {
            width: (rect.right - rect.left) as u32,
            height: (rect.bottom - rect.top) as u32,
        })
    }

    pub fn candidate(
        window: NativeWindow,
        lifetime: u64,
        source: crate::swapchain::SourceIdentity,
    ) -> crate::swapchain::Candidate {
        crate::swapchain::Candidate {
            source,
            window: crate::swapchain::WindowIdentity {
                handle: window.0 as u64,
                lifetime,
            },
            title: window.title().unwrap_or_default(),
        }
    }

    /// Called after the fixed assignment commits. Keep the returned guard on
    /// the application-facing object until that binding ends, not on an IPC
    /// connection that can disconnect independently.
    #[cfg(windows)]
    pub fn bind_fixed(
        binding: &crate::swapchain::FixedSurfaceBinding,
    ) -> windows::core::Result<polymer_os_windows::FixedWindowBinding> {
        polymer_os_windows::FixedWindowBinding::new(NativeWindow(binding.window().handle as isize))
    }
}
