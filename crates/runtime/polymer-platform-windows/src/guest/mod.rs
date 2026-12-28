//! Windows implementation of the native guest session.

mod audio;
mod injection;
mod launch;
mod process;
mod target;

use self::audio::AudioWorker;
use self::target::TargetProcess;
use crate::NativeWindow;
use polymer_ipc::input::host::InputIpcListener;
use polymer_platform::{
    AudioState, Guest, GuestInput, GuestWindowId, HotkeyChord, NormalizedVolume,
    ProcessArchitecture, ProcessExitReceiver, ProcessId,
};
use polymer_protocol::input::{HostInputEvent, KeyCode};
use std::{
    io,
    sync::atomic::{AtomicU32, Ordering},
    time::Instant,
};

/// Selected by the host at compile time. Isolation has no separate runtime protocol.
pub struct GuestPlatform;

struct WindowsGuest {
    process: Option<TargetProcess>,
    process_id: ProcessId,
    architecture: ProcessArchitecture,
    input: InputIpcListener,
    audio: AudioWorker,
    sequence: AtomicU32,
    started: Instant,
}

impl WindowsGuest {
    fn new(process: TargetProcess, input: InputIpcListener) -> io::Result<Self> {
        let process_id = ProcessId(process.child.id());
        let audio = match AudioWorker::spawn(process_id) {
            Ok(audio) => audio,
            Err(error) => {
                let _ = process.terminate_tree_and_wait();
                return Err(error);
            }
        };
        Ok(Self {
            architecture: process.architecture,
            process: Some(process),
            process_id,
            input,
            audio,
            sequence: AtomicU32::new(0),
            started: Instant::now(),
        })
    }

    fn send_hotkey(&self, window: GuestWindowId, chord: HotkeyChord) -> io::Result<()> {
        chord.dispatch(
            |code| {
                NativeWindow::keyboard_code(code).ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("unknown KeyboardEvent code '{code}'"),
                    )
                })
            },
            |key, pressed| self.send_key(window, key, pressed),
        )
    }

    fn send_key(
        &self,
        window: GuestWindowId,
        (virtual_key, scan_code, extended): (u32, u16, bool),
        pressed: bool,
    ) {
        self.input.publish_host_action(HostInputEvent::Key {
            code: KeyCode::new("hotkey"),
            virtual_key: virtual_key as u16,
            scan_code,
            pressed,
            repeat: false,
            extended,
            target_window: window.0,
            timestamp_ms: self.started.elapsed().as_millis() as u32,
            sequence: self.sequence.fetch_add(1, Ordering::AcqRel) + 1,
        });
    }
}

impl Guest for WindowsGuest {
    fn id(&self) -> ProcessId {
        self.process_id
    }
    fn architecture(&self) -> ProcessArchitecture {
        self.architecture
    }

    fn subscribe_exit(&self) -> io::Result<ProcessExitReceiver> {
        let process = self
            .process
            .as_ref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "guest has exited"))?;
        process.child.subscribe_exit()
    }

    fn send_input(&self, input: GuestInput) -> io::Result<()> {
        match input {
            GuestInput::Host(event) => {
                self.input.publish_host(event);
                Ok(())
            }
            GuestInput::Hotkey { window, chord } => self.send_hotkey(window, chord),
        }
    }

    fn on_audio_change(&mut self, wake: std::sync::Arc<dyn Fn() + Send + Sync>) {
        self.audio.on_change(wake);
    }

    fn audio_state(&self) -> io::Result<AudioState> {
        Ok(self.audio.state())
    }
    fn set_volume(&self, volume: NormalizedVolume) -> io::Result<()> {
        self.audio.set_volume(volume);
        Ok(())
    }
    fn set_muted(&self, muted: bool) -> io::Result<()> {
        self.audio.set_muted(muted);
        Ok(())
    }

    fn terminate_tree_and_wait(&mut self) -> io::Result<()> {
        let result = self
            .process
            .take()
            .map_or(Ok(()), TargetProcess::terminate_tree_and_wait);
        self.audio.shutdown();
        result
    }
}

impl Drop for WindowsGuest {
    fn drop(&mut self) {
        let _ = self.terminate_tree_and_wait();
    }
}
