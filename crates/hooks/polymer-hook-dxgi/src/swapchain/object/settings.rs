use super::*;
impl VirtualDxgiSwapchain {
    pub(super) unsafe extern "system" fn set_fullscreen(
        _: *mut c_void,
        fullscreen: windows::core::BOOL,
        target: *mut c_void,
    ) -> HRESULT {
        if fullscreen.as_bool() || !target.is_null() {
            DXGI_ERROR_UNSUPPORTED
        } else {
            S_OK
        }
    }
    pub(super) unsafe extern "system" fn fullscreen(
        _: *mut c_void,
        fullscreen: *mut windows::core::BOOL,
        output: *mut *mut c_void,
    ) -> HRESULT {
        if !fullscreen.is_null() {
            unsafe {
                fullscreen.write(windows::core::BOOL(0));
            }
        }
        if !output.is_null() {
            unsafe {
                output.write(std::ptr::null_mut());
            }
        }
        S_OK
    }
    pub(super) unsafe extern "system" fn fullscreen_desc(
        _: *mut c_void,
        output: *mut DXGI_SWAP_CHAIN_FULLSCREEN_DESC,
    ) -> HRESULT {
        if output.is_null() {
            return E_POINTER;
        }
        unsafe {
            output.write(DXGI_SWAP_CHAIN_FULLSCREEN_DESC {
                Windowed: windows::core::BOOL(1),
                ..Default::default()
            });
        }
        S_OK
    }
    pub(super) unsafe extern "system" fn hwnd(this: *mut c_void, output: *mut HWND) -> HRESULT {
        unsafe { Self::write_out(output, Self::from_this(this).window, S_OK) }
    }
    pub(super) unsafe extern "system" fn core_window(
        _: *mut c_void,
        _: *const GUID,
        output: *mut *mut c_void,
    ) -> HRESULT {
        unsafe { Self::write_out(output, std::ptr::null_mut(), DXGI_ERROR_INVALID_CALL) }
    }
    pub(super) unsafe extern "system" fn containing_output(
        this: *mut c_void,
        output: *mut *mut c_void,
    ) -> HRESULT {
        if output.is_null() {
            return E_POINTER;
        }
        unsafe {
            output.write(std::ptr::null_mut());
        }
        let this = unsafe { Self::from_this(this) };
        Self::guarded(|| {
            let monitor = unsafe {
                windows::Win32::Graphics::Gdi::MonitorFromWindow(
                    this.window,
                    windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTOPRIMARY,
                )
            };
            let factory: IDXGIFactory1 = this.parent.cast()?;
            let outputs = (0..)
                .map_while(|index| unsafe { factory.EnumAdapters1(index) }.ok())
                .flat_map(|adapter| {
                    (0..).map_while(move |index| unsafe { adapter.EnumOutputs(index) }.ok())
                })
                .collect::<Vec<_>>();
            let found = outputs
                .iter()
                .find(|candidate| {
                    unsafe { candidate.GetDesc() }
                        .is_ok_and(|description| description.Monitor == monitor)
                })
                .or_else(|| outputs.first())
                .ok_or_else(|| Error::from_hresult(DXGI_ERROR_NOT_FOUND))?;
            unsafe {
                output.write(found.clone().into_raw());
            }
            Ok(())
        })
    }
    pub(super) unsafe extern "system" fn restrict_output(
        _: *mut c_void,
        output: *mut *mut c_void,
    ) -> HRESULT {
        unsafe { Self::write_out(output, std::ptr::null_mut(), S_OK) }
    }
    pub(super) unsafe extern "system" fn mono(_: *mut c_void) -> windows::core::BOOL {
        windows::core::BOOL(0)
    }
    pub(super) unsafe extern "system" fn set_background(
        this: *mut c_void,
        color: *const DXGI_RGBA,
    ) -> HRESULT {
        let Some(color) = (unsafe { color.as_ref() }) else {
            return E_POINTER;
        };
        if ![color.r, color.g, color.b, color.a]
            .iter()
            .all(|value| value.is_finite() && (0.0..=1.0).contains(value))
        {
            return E_INVALIDARG;
        }
        // Opaque stretch presentation never exposes the background, but DXGI
        // still stores it and returns the exact state to subsequent queries.
        *unsafe { Self::from_this(this) }.background.lock() = *color;
        S_OK
    }
    pub(super) unsafe extern "system" fn background(
        this: *mut c_void,
        output: *mut DXGI_RGBA,
    ) -> HRESULT {
        unsafe { Self::write_out(output, *Self::from_this(this).background.lock(), S_OK) }
    }
    pub(super) unsafe extern "system" fn set_rotation(
        _: *mut c_void,
        rotation: DXGI_MODE_ROTATION,
    ) -> HRESULT {
        if rotation == DXGI_MODE_ROTATION_IDENTITY {
            S_OK
        } else {
            DXGI_ERROR_INVALID_CALL
        }
    }
    pub(super) unsafe extern "system" fn rotation(
        _: *mut c_void,
        output: *mut DXGI_MODE_ROTATION,
    ) -> HRESULT {
        unsafe { Self::write_out(output, DXGI_MODE_ROTATION_IDENTITY, S_OK) }
    }
    pub(super) unsafe extern "system" fn set_source(
        this: *mut c_void,
        width: u32,
        height: u32,
    ) -> HRESULT {
        let desc = unsafe { Self::from_this(this) }.description;
        if width == desc.Width && height == desc.Height {
            S_OK
        } else {
            DXGI_ERROR_INVALID_CALL
        }
    }
    pub(super) unsafe extern "system" fn source(
        this: *mut c_void,
        width: *mut u32,
        height: *mut u32,
    ) -> HRESULT {
        if width.is_null() || height.is_null() {
            return E_POINTER;
        }
        let desc = unsafe { Self::from_this(this) }.description;
        unsafe {
            width.write(desc.Width);
            height.write(desc.Height);
        }
        S_OK
    }
    pub(super) unsafe extern "system" fn set_latency(this: *mut c_void, latency: u32) -> HRESULT {
        let object = unsafe { Self::from_this(this) };
        if latency == 0 || latency > 16 {
            return E_INVALIDARG;
        }
        Self::guarded(|| object.driver.set_maximum_latency(latency))
    }
    pub(super) unsafe extern "system" fn latency(this: *mut c_void, output: *mut u32) -> HRESULT {
        let object = unsafe { Self::from_this(this) };
        unsafe { Self::write_out(output, object.driver.maximum_latency(), S_OK) }
    }
    pub(super) unsafe extern "system" fn latency_handle(this: *mut c_void) -> HANDLE {
        unsafe { Self::from_this(this) }.driver.latency_handle()
    }
    pub(super) unsafe extern "system" fn set_matrix(
        _: *mut c_void,
        _: *const DXGI_MATRIX_3X2_F,
    ) -> HRESULT {
        DXGI_ERROR_INVALID_CALL
    }
    pub(super) unsafe extern "system" fn matrix(
        _: *mut c_void,
        _: *mut DXGI_MATRIX_3X2_F,
    ) -> HRESULT {
        DXGI_ERROR_INVALID_CALL
    }
    pub(super) unsafe extern "system" fn color_support(
        _: *mut c_void,
        color: DXGI_COLOR_SPACE_TYPE,
        output: *mut u32,
    ) -> HRESULT {
        if output.is_null() {
            return E_POINTER;
        }
        let support = if color == DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709 {
            DXGI_SWAP_CHAIN_COLOR_SPACE_SUPPORT_FLAG_PRESENT.0 as u32
        } else {
            0
        };
        unsafe {
            output.write(support);
        }
        S_OK
    }
    pub(super) unsafe extern "system" fn set_color(
        _: *mut c_void,
        color: DXGI_COLOR_SPACE_TYPE,
    ) -> HRESULT {
        if color == DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709 {
            S_OK
        } else {
            E_INVALIDARG
        }
    }
}
