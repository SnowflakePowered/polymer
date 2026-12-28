mod events;
mod sessions;

use crate::ProcessId;
use parking_lot::Mutex;
use polymer_platform::{AudioState, NormalizedVolume};
use sessions::Sessions;
use std::{
    sync::{
        Arc, OnceLock,
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
};
use windows::Win32::Media::Audio::eMultimedia;

enum Command {
    Reconnect,
    Scan,
    Read,
    Apply,
    Quit,
}

#[derive(Default)]
struct AudioControl {
    audio: AudioState,
    pending: bool,
}

#[derive(Default)]
struct AudioShared {
    state: Mutex<AudioControl>,
    wake: OnceLock<Arc<dyn Fn() + Send + Sync>>,
}

pub(super) struct AudioWorker {
    shared: Arc<AudioShared>,
    sender: Sender<Command>,
    worker: Option<JoinHandle<()>>,
}

impl AudioWorker {
    pub(super) fn spawn(process_id: ProcessId) -> std::io::Result<Self> {
        let shared = Arc::<AudioShared>::default();
        let (sender, receiver) = mpsc::channel();
        let changes = sender.clone();
        let worker_shared = shared.clone();
        let worker = thread::Builder::new()
            .name(format!("polymer-audio-{}", process_id.0))
            .spawn(move || worker_shared.run(process_id, changes, receiver))?;
        Ok(Self {
            shared,
            sender,
            worker: Some(worker),
        })
    }

    pub(super) fn on_change(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        let _ = self.shared.wake.set(wake);
    }

    pub(super) fn state(&self) -> AudioState {
        self.shared.state.lock().audio
    }

    pub(super) fn set_volume(&self, volume: NormalizedVolume) {
        let mut state = self.shared.state.lock();
        state.audio.volume = volume;
        state.pending = true;
        let _ = self.sender.send(Command::Apply);
    }

    pub(super) fn set_muted(&self, muted: bool) {
        let mut state = self.shared.state.lock();
        state.audio.muted = muted;
        state.pending = true;
        let _ = self.sender.send(Command::Apply);
    }

    pub(super) fn shutdown(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = self.sender.send(Command::Quit);
            let _ = worker.join();
        }
    }
}

impl Drop for AudioWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl AudioShared {
    fn run(&self, root: ProcessId, sender: Sender<Command>, receiver: Receiver<Command>) {
        let changes = sender.clone();
        let _output = polymer_os_windows::DefaultOutputWatcher::for_role(eMultimedia, move || {
            let _ = changes.send(Command::Reconnect);
        });
        let mut sessions = None;
        let mut configured = false;
        let _ = sender.send(Command::Reconnect);
        while let Ok(command) = receiver.recv() {
            if matches!(command, Command::Quit) {
                break;
            }
            if matches!(command, Command::Reconnect) {
                sessions = Sessions::open(sender.clone()).ok();
            }
            let mut current = self.state.lock();
            let mut state = current.audio;
            let apply = std::mem::take(&mut current.pending);
            drop(current);
            configured |= apply;
            if let Some(sessions) = &mut sessions {
                if matches!(command, Command::Reconnect | Command::Scan) {
                    let _ = sessions.scan(root, (configured && !apply).then_some(state));
                }
                if apply {
                    sessions.apply(state);
                }
                sessions.read(&mut state);
            } else {
                state.active_sessions = 0;
                state.available = false;
            }
            let mut current = self.state.lock();
            if current.pending {
                continue;
            }
            let changed = state != current.audio;
            current.audio = state;
            drop(current);
            if changed && let Some(wake) = self.wake.get() {
                wake();
            }
        }
    }
}
