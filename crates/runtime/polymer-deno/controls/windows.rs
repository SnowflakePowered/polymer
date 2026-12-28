use super::{Controls, Unsubscribe};
use polymer_os_windows::DefaultOutputWatcher;
use std::{ffi::c_void, io, ptr};
use windows::Win32::{
    Devices::Display::{
        DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED,
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS,
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED, DISPLAYCONFIG_PATH_INFO,
        GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
    },
    Foundation::HANDLE,
    Media::Audio::{
        AUDIO_VOLUME_NOTIFICATION_DATA,
        Endpoints::{
            IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
        },
        IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender,
    },
    System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    },
    System::Power::{
        DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, HPOWERNOTIFY, PowerSettingRegisterNotification,
        PowerSettingUnregisterNotification,
    },
    System::SystemServices::GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS,
    UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK,
};
use windows::core::implement;

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeCallback;

impl IAudioEndpointVolumeCallback_Impl for VolumeCallback_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        Controls::changed(true, false);
        Ok(())
    }
}

impl Controls {
    pub(super) fn internal_displays_only() -> bool {
        let (mut paths, mut modes) = (0, 0);
        unsafe {
            if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes).is_err() {
                return false;
            }
            let mut targets = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
            let mut info = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
            if QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut paths,
                targets.as_mut_ptr(),
                &mut modes,
                info.as_mut_ptr(),
                None,
            )
            .is_err()
            {
                return false;
            }
            paths != 0
                && targets[..paths as usize].iter().all(|path| {
                    matches!(
                        path.targetInfo.outputTechnology,
                        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
                            | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
                            | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS
                            | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED
                    )
                })
        }
    }

    pub(super) fn listen(volume: bool) -> Option<Unsubscribe> {
        if !volume {
            return Self::watch_display();
        }
        let output =
            DefaultOutputWatcher::for_role(eMultimedia, || Self::changed(true, true)).ok()?;
        let endpoint = Self::endpoint().ok()?;
        let callback: IAudioEndpointVolumeCallback = VolumeCallback.into();
        unsafe { endpoint.RegisterControlChangeNotify(&callback).ok()? };
        Some(Box::new(move || {
            unsafe {
                let _ = endpoint.UnregisterControlChangeNotify(&callback);
            }
            drop((callback, endpoint, output));
        }))
    }

    fn watch_display() -> Option<Unsubscribe> {
        unsafe extern "system" fn brightness_changed(
            _: *const c_void,
            _: u32,
            _: *const c_void,
        ) -> u32 {
            Controls::changed(false, false);
            0
        }
        let mut parameters = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(brightness_changed),
            Context: ptr::null_mut(),
        };
        let mut handle = ptr::null_mut();
        unsafe {
            PowerSettingRegisterNotification(
                &GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS,
                DEVICE_NOTIFY_CALLBACK,
                HANDLE(ptr::from_mut(&mut parameters).cast()),
                &mut handle,
            )
            .ok()
            .ok()?;
        }
        Some(Box::new(move || unsafe {
            let _ = PowerSettingUnregisterNotification(HPOWERNOTIFY(handle as isize));
        }))
    }

    pub(super) fn volume(value: Option<f32>) -> io::Result<f32> {
        unsafe {
            let initialized = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let result = Self::endpoint().and_then(|endpoint| {
                if let Some(level) = value {
                    endpoint.SetMasterVolumeLevelScalar(level, ptr::null())?;
                }
                endpoint.GetMasterVolumeLevelScalar()
            });
            if initialized {
                CoUninitialize();
            }
            result.map_err(io::Error::other)
        }
    }

    fn endpoint() -> windows::core::Result<IAudioEndpointVolume> {
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            device.Activate(CLSCTX_ALL, None)
        }
    }
}
