use polymer_deno::polymer::InstanceToken;
use serde_json::Value;
use std::time::Duration;
use tokio::sync::watch;

static GAME: parking_lot::Mutex<Option<watch::Receiver<()>>> = parking_lot::Mutex::new(None);

pub struct LaunchPermit(watch::Sender<()>);

impl LaunchPermit {
    pub(super) fn acquire() -> Option<Self> {
        let mut current = GAME.lock();
        if current
            .as_ref()
            .is_some_and(|owner| owner.has_changed().is_ok())
        {
            return None;
        }
        let (permit, owner) = watch::channel(());
        *current = Some(owner);
        Some(Self(permit))
    }

    pub(super) fn current() -> Option<watch::Receiver<()>> {
        GAME.lock()
            .clone()
            .filter(|owner| owner.has_changed().is_ok())
    }

    pub fn owns(&self, owner: &watch::Receiver<()>) -> bool {
        self.0.subscribe().same_channel(owner)
    }
}

#[derive(actix::Message)]
#[rtype(result = "Result<bool, String>")]
pub struct ConfirmLaunch {
    pub owner: watch::Receiver<()>,
    pub prepared: bool,
}

#[derive(actix::Message)]
#[rtype(result = "Result<(), String>")]
pub struct Launch {
    pub token: InstanceToken,
    pub options: Value,
    pub prepared_filesystem: polymer_vfs::PreparedFilesystemLaunch,
    pub permit: LaunchPermit,
    pub controller_session: Option<polymer_pluginhost::controller::ControllerSession>,
    pub relay: Option<polymer_retroachievements::RelayLaunch>,
}

#[derive(actix::Message)]
#[rtype(result = "()")]
pub struct Close {
    pub token: InstanceToken,
    pub resumable: bool,
}

#[derive(actix::Message)]
#[rtype(result = "()")]
pub struct SetVolume {
    pub token: InstanceToken,
    pub volume: f64,
}

#[derive(actix::Message)]
#[rtype(result = "()")]
pub struct SetMuted {
    pub token: InstanceToken,
    pub muted: bool,
}

#[derive(actix::Message)]
#[rtype(result = "()")]
pub struct Message {
    pub token: InstanceToken,
    pub name: String,
    pub args: Value,
}

#[derive(actix::Message)]
#[rtype(result = "()")]
pub struct TextInputReply {
    pub token: InstanceToken,
    pub reply: Value,
}

#[derive(actix::Message)]
#[rtype(result = "()")]
pub struct Input {
    pub token: InstanceToken,
    pub active: bool,
}

#[derive(actix::Message)]
#[rtype(result = "Result<(), String>")]
pub struct PauseState {
    pub token: InstanceToken,
    pub pause: bool,
    pub timeout: Duration,
}

#[derive(actix::Message)]
#[rtype(result = "Result<(), String>")]
pub struct ChangeDisc {
    pub token: InstanceToken,
    pub index: u32,
}

#[derive(actix::Message)]
#[rtype(result = "Result<(), String>")]
pub struct StateAction {
    pub token: InstanceToken,
    pub slot: u32,
    pub save: bool,
    pub timeout: Duration,
}
