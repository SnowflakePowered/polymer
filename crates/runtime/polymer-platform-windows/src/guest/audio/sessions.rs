use super::{Command, events::Events};
use crate::{ProcessId, process_tree_ids};
use polymer_platform::{AudioState, NormalizedVolume};
use std::sync::mpsc::Sender;
use windows::{
    Win32::{
        Media::Audio::{
            AudioSessionStateExpired, IAudioSessionControl, IAudioSessionControl2,
            IAudioSessionEvents, IAudioSessionManager2, IAudioSessionNotification,
            IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eMultimedia, eRender,
        },
        System::Com::{CLSCTX_ALL, CoCreateInstance},
    },
    core::{Interface, Result},
};

struct Session {
    control: IAudioSessionControl,
    events: IAudioSessionEvents,
    volume: ISimpleAudioVolume,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = unsafe {
            self.control
                .UnregisterAudioSessionNotification(&self.events)
        };
    }
}

pub(super) struct Sessions {
    manager: IAudioSessionManager2,
    notifications: IAudioSessionNotification,
    streams: Vec<Session>,
}

impl Sessions {
    pub fn open(sender: Sender<Command>) -> Result<Self> {
        let devices: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        let endpoint = unsafe { devices.GetDefaultAudioEndpoint(eRender, eMultimedia)? };
        let manager: IAudioSessionManager2 = unsafe { endpoint.Activate(CLSCTX_ALL, None)? };
        let notifications: IAudioSessionNotification = Events(sender).into();
        unsafe { manager.RegisterSessionNotification(&notifications)? };
        Ok(Self {
            manager,
            notifications,
            streams: Vec::new(),
        })
    }

    pub fn scan(&mut self, root: ProcessId, desired: Option<AudioState>) -> Result<()> {
        let processes = process_tree_ids(root).unwrap_or_else(|_| vec![root]);
        let enumerator = unsafe { self.manager.GetSessionEnumerator()? };
        let count = unsafe { enumerator.GetCount()? };
        let mut streams = Vec::new();
        for index in 0..count {
            let Ok(control) = (unsafe { enumerator.GetSession(index) }) else {
                continue;
            };
            if !unsafe { control.GetState() }.is_ok_and(|s| s != AudioSessionStateExpired) {
                continue;
            }
            if let Some(i) = self.streams.iter().position(|s| s.control == control) {
                streams.push(self.streams.swap_remove(i));
            } else if let Ok(Some(session)) = self.subscribe(control, &processes) {
                if let Some(state) = desired {
                    session.apply(state);
                }
                streams.push(session);
            }
        }
        self.streams = streams;
        Ok(())
    }

    fn subscribe(
        &self,
        control: IAudioSessionControl,
        processes: &[ProcessId],
    ) -> Result<Option<Session>> {
        let pid = unsafe { control.cast::<IAudioSessionControl2>()?.GetProcessId()? };
        if !processes.iter().any(|p| p.0 == pid) {
            return Ok(None);
        }
        let events = self.notifications.cast::<IAudioSessionEvents>()?;
        let volume = control.cast()?;
        unsafe { control.RegisterAudioSessionNotification(&events)? };
        Ok(Some(Session {
            control,
            events,
            volume,
        }))
    }

    pub fn apply(&self, state: AudioState) {
        for stream in &self.streams {
            stream.apply(state);
        }
    }

    pub fn read(&self, state: &mut AudioState) {
        state.active_sessions = self.streams.len();
        state.available = !self.streams.is_empty();
        if let Some(stream) = self.streams.first() {
            if let Ok(volume) = unsafe { stream.volume.GetMasterVolume() } {
                state.volume = NormalizedVolume::new(volume).unwrap_or_default();
            }
            if let Ok(muted) = unsafe { stream.volume.GetMute() } {
                state.muted = muted.as_bool();
            }
        }
    }
}

impl Session {
    fn apply(&self, state: AudioState) {
        unsafe {
            let _ = self
                .volume
                .SetMasterVolume(state.volume.get(), std::ptr::null());
            let _ = self.volume.SetMute(state.muted, std::ptr::null());
        }
    }
}

impl Drop for Sessions {
    fn drop(&mut self) {
        let _ = unsafe {
            self.manager
                .UnregisterSessionNotification(&self.notifications)
        };
    }
}
