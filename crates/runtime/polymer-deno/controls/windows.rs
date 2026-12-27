use super::Controls;
use std::io;
use windows::Win32::{
    Media::Audio::{
        Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia,
        eRender,
    },
    System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    },
};

impl Controls {
    pub(super) fn volume(value: Option<f32>) -> io::Result<f32> {
        unsafe {
            let initialized = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let result = Self::endpoint_volume(value);
            if initialized {
                CoUninitialize();
            }
            result.map_err(io::Error::other)
        }
    }

    unsafe fn endpoint_volume(value: Option<f32>) -> windows::core::Result<f32> {
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            let endpoint: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
            if let Some(level) = value {
                endpoint.SetMasterVolumeLevelScalar(level, std::ptr::null())?;
            }
            endpoint.GetMasterVolumeLevelScalar()
        }
    }
}
