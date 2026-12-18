use super::watchdog::Watchdog;
use rustix::process::{Pid, Signal};
use std::{
    fs, io,
    path::PathBuf,
    sync::{Arc, Mutex},
};

/// Every process a launch started, which termination must reach.
#[derive(Clone)]
pub(crate) enum TreeMembership {
    /// The cgroup of the systemd scope the tree started in, and of every scope
    /// its leader moved into later, as `flatpak run` does. Cgroups also hold
    /// descendants that left the process group or daemonized.
    Scopes(Arc<Mutex<Vec<String>>>),
    Group(u32),
}

impl TreeMembership {
    pub fn contains(&self, pid: u32) -> bool {
        match self {
            Self::Scopes(scopes) => Self::cgroup(&pid.to_string()).is_ok_and(|cgroup| {
                scopes
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|scope| cgroup.starts_with(scope.as_str()))
            }),
            Self::Group(group) => Self::group_of(&pid.to_string()) == Some(*group),
        }
    }

    pub(super) fn cgroup(process: &str) -> io::Result<String> {
        let contents = fs::read_to_string(format!("/proc/{process}/cgroup"))?;
        contents
            .lines()
            .find_map(|line| line.strip_prefix("0::"))
            .map(|cgroup| cgroup.trim_end_matches(" (deleted)").to_owned())
            .ok_or_else(|| io::Error::other("the process has no cgroup v2 membership"))
    }

    fn group_of(pid: &str) -> Option<u32> {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let (_, fields) = stat.rsplit_once(')')?;
        fields.split_whitespace().nth(2)?.parse().ok()
    }

    fn kill_file(scope: &str) -> PathBuf {
        PathBuf::from("/sys/fs/cgroup")
            .join(scope.trim_start_matches('/'))
            .join("cgroup.kill")
    }

    /// What the watchdog signals for this tree: cgroup kill files, or a
    /// process group ID.
    pub(super) fn targets(&self) -> Vec<String> {
        match self {
            Self::Scopes(scopes) => scopes
                .lock()
                .unwrap()
                .iter()
                .map(|scope| Self::kill_file(scope).to_string_lossy().into_owned())
                .collect(),
            Self::Group(group) => vec![group.to_string()],
        }
    }

    /// Adds the scope `leader` now lives in, when it has left the tree's
    /// known scopes.
    pub(super) fn follow(&self, leader: u32, watchdog: &Watchdog) {
        let Self::Scopes(scopes) = self else {
            return;
        };
        let Ok(cgroup) = Self::cgroup(&leader.to_string()) else {
            return;
        };
        let mut scopes = scopes.lock().unwrap();
        if scopes
            .iter()
            .any(|scope| cgroup.starts_with(scope.as_str()))
        {
            return;
        }
        watchdog.guard(&Self::kill_file(&cgroup).to_string_lossy());
        scopes.push(cgroup);
    }

    pub(super) fn kill(&self) -> io::Result<()> {
        match self {
            Self::Scopes(scopes) => {
                for scope in scopes.lock().unwrap().iter() {
                    match fs::write(Self::kill_file(scope), "1") {
                        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                        _ => {}
                    }
                }
                Ok(())
            }
            Self::Group(group) => {
                let group = Pid::from_raw(*group as i32).expect("child PIDs are positive");
                match rustix::process::kill_process_group(group, Signal::KILL) {
                    Err(rustix::io::Errno::SRCH) => Ok(()),
                    result => result.map_err(io::Error::from),
                }
            }
        }
    }

    pub(super) fn alive(&self) -> io::Result<bool> {
        match self {
            Self::Scopes(scopes) => {
                for scope in scopes.lock().unwrap().iter() {
                    if Self::populated(scope)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            Self::Group(group) => Self::group_members(*group),
        }
    }

    fn populated(scope: &str) -> io::Result<bool> {
        let events = Self::kill_file(scope).with_file_name("cgroup.events");
        match fs::read_to_string(events) {
            Ok(events) => Ok(events.lines().any(|line| line == "populated 1")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Whether any process other than the zombie leader is still in the group.
    fn group_members(group: u32) -> io::Result<bool> {
        for entry in fs::read_dir("/proc")? {
            let name = entry?.file_name();
            let Some(pid) = name
                .to_str()
                .filter(|pid| pid.bytes().all(|b| b.is_ascii_digit()))
            else {
                continue;
            };
            if *pid != group.to_string() && Self::group_of(pid) == Some(group) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
