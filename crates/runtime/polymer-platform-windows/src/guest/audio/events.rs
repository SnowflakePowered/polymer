use super::Command;
use std::sync::mpsc::Sender;
use windows::{
    Win32::Media::Audio::{
        AudioSessionDisconnectReason, AudioSessionState, IAudioSessionControl, IAudioSessionEvents,
        IAudioSessionEvents_Impl, IAudioSessionNotification, IAudioSessionNotification_Impl,
    },
    core::{BOOL, GUID, PCWSTR, Ref, Result, implement},
};

#[implement(IAudioSessionNotification, IAudioSessionEvents)]
pub(super) struct Events(pub Sender<Command>);

impl IAudioSessionNotification_Impl for Events_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> Result<()> {
        let _ = self.0.send(Command::Scan);
        Ok(())
    }
}

impl IAudioSessionEvents_Impl for Events_Impl {
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> Result<()> {
        let _ = self.0.send(Command::Read);
        Ok(())
    }

    fn OnStateChanged(&self, _: AudioSessionState) -> Result<()> {
        let _ = self.0.send(Command::Scan);
        Ok(())
    }

    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        let _ = self.0.send(Command::Scan);
        Ok(())
    }

    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> {
        Ok(())
    }
}
