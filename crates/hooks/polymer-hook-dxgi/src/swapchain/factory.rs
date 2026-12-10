use super::{SwapchainCreateInfo, VirtualDxgiDriver, VirtualDxgiSwapchain};
use polymer_platform_windows::{FixedWindowBinding, NativeWindow, WindowLifetime};
use polymer_presentation::{
    Extent2D,
    producer::{ProducerSession, ProducerWindows},
    swapchain::{
        AssignmentRegistry, FixedSurfaceBinding, SourceIdentity, SourceRegistration,
        SwapchainBackend, SwapchainController,
    },
};
use std::{ffi::c_void, sync::Arc};
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG, E_POINTER, HWND, S_FALSE, S_OK},
        Graphics::Dxgi::*,
    },
    core::{Error, IUnknown, Interface},
};

/// Native device binding shared by the D3D11 and D3D12 virtual swapchain claims.
pub trait DxgiSwapchainFactory: Sized {
    const API: &'static str;
    type Backend: SwapchainBackend<Error = Error>;

    fn open(device_or_queue: &IUnknown) -> windows::core::Result<Option<Self>>;
    fn device(&self) -> windows::core::Result<IUnknown>;
    fn create_info(
        &self,
        description: &DXGI_SWAP_CHAIN_DESC1,
    ) -> <Self::Backend as SwapchainBackend>::CreateInfo;
    fn driver(
        self,
        controller: SwapchainController<Self::Backend>,
        registration: SourceRegistration,
        fixed: FixedWindowBinding,
    ) -> windows::core::Result<Arc<dyn VirtualDxgiDriver>>;

    /// # Safety
    /// Arguments follow the DXGI creation callback contract.
    unsafe extern "system" fn claim(
        info: *const SwapchainCreateInfo,
        output: *mut *mut c_void,
    ) -> i32 {
        if info.is_null() || output.is_null() {
            return E_POINTER.0;
        }
        let result = std::panic::catch_unwind(|| unsafe { Self::create(&*info) });
        match result {
            Ok(Ok(Some(swapchain))) => {
                unsafe {
                    output.write(swapchain.into_raw());
                }
                S_OK.0
            }
            Ok(Ok(None)) => S_FALSE.0,
            Ok(Err(error)) => {
                tracing::error!(%error, "virtual {} creation rejected", Self::API);
                error.code().0
            }
            Err(_) => E_FAIL.0,
        }
    }

    /// # Safety
    /// `info` pointers must be live for the duration of the call.
    unsafe fn create(info: &SwapchainCreateInfo) -> windows::core::Result<Option<IDXGISwapChain3>> {
        let Some(unknown) = (unsafe { IUnknown::from_raw_borrowed(&info.device_or_queue) }) else {
            return Ok(None);
        };
        let Some(native) = Self::open(unknown)? else {
            return Ok(None);
        };
        let window = NativeWindow(info.window as isize);
        let lifetime = WindowLifetime::identify(window)?;
        let device = native.device()?;
        let source = SourceIdentity::serial(device.as_raw() as u64).ok_or_else(|| {
            Error::new(
                E_FAIL,
                format!("virtual {} source identity exhausted", Self::API),
            )
        })?;
        let registry =
            AssignmentRegistry::global().map_err(|error| Error::new(E_INVALIDARG, error))?;
        let registration = registry
            .register(ProducerWindows::candidate(window, lifetime, source))
            .map_err(|error| Error::new(E_FAIL, error))?;
        let mut extent = Extent2D {
            width: info.description.Width,
            height: info.description.Height,
        };
        if extent.width == 0 || extent.height == 0 {
            let client = ProducerWindows::client_extent(window)?;
            if extent.width == 0 {
                extent.width = client.width;
            }
            if extent.height == 0 {
                extent.height = client.height;
            }
        }
        let Some(reservation) = registration.reserve(extent) else {
            return Ok(None);
        };
        let binding = reservation.shared_binding();
        let description = Self::description(info, &binding)?;
        let factory = unsafe { IUnknown::from_raw_borrowed(&info.factory) }
            .ok_or_else(|| Error::from_hresult(E_POINTER))?
            .clone();
        let fixed = ProducerWindows::bind_fixed(&binding)?;
        let session = ProducerSession::connect(
            &polymer_hook::config::session()
                .map_err(|error| Error::new(E_FAIL, error.to_string()))?,
        )
        .map_err(|error| Error::new(E_FAIL, error.to_string()))?;
        let controller = SwapchainController::<Self::Backend>::create(
            native.create_info(&description),
            binding,
            session,
        )
        .map_err(|failure| {
            Error::new(E_FAIL, format!("virtual stream setup: {:?}", failure.error))
        })?;
        let driver = native.driver(controller, registration, fixed)?;
        let object =
            VirtualDxgiSwapchain::create(factory, device, HWND(info.window), description, driver)?;
        reservation
            .commit()
            .map_err(|error| Error::new(E_FAIL, error))?;
        Ok(Some(object))
    }

    fn description(
        info: &SwapchainCreateInfo,
        binding: &FixedSurfaceBinding,
    ) -> windows::core::Result<DXGI_SWAP_CHAIN_DESC1> {
        if !info.restrict_to_output.is_null()
            || unsafe { info.fullscreen.as_ref() }
                .is_some_and(|fullscreen| !fullscreen.Windowed.as_bool())
        {
            return Err(Error::new(
                DXGI_ERROR_UNSUPPORTED,
                format!(
                    "virtual {} requires unrestricted windowed presentation",
                    Self::API
                ),
            ));
        }
        let mut description = info.description;
        description.Width = binding.extent().width;
        description.Height = binding.extent().height;
        VirtualDxgiSwapchain::validate(HWND(info.window), &description)?;
        let supported = DXGI_USAGE_RENDER_TARGET_OUTPUT | DXGI_USAGE_SHADER_INPUT;
        if description.BufferUsage.0 & !supported.0 != 0
            || !description
                .BufferUsage
                .contains(DXGI_USAGE_RENDER_TARGET_OUTPUT)
        {
            return Err(Error::new(
                DXGI_ERROR_UNSUPPORTED,
                format!("unsupported virtual {} buffer usage", Self::API),
            ));
        }
        Ok(description)
    }
}
