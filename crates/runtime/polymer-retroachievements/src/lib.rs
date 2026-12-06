//! The RetroAchievements relay: a loopback server emulators send their RetroAchievements
//! traffic through, which forwards it and builds each launch's live session from it.

mod relay;
mod session;

pub use relay::{Relay, RelayLaunch};
pub use session::{
    Achievement, AchievementSession, AchievementUnlock, RelayEvent, Score, SessionGame,
    SessionObserver, Unlocked,
};
