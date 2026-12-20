use rustix::process::{Pid, Signal};
use std::{fs, io, path::PathBuf};

/// Every process a launch started, which termination must reach.
#[derive(Clone)]
pub(crate) enum TreeMembership {
    /// The cgroup of the systemd scope the tree started in, which also holds
    /// descendants that left the process group or daemonized.
    Scope(String),
    Group(u32),
}

impl TreeMembership {
    pub fn contains(&self, pid: u32) -> bool {
        match self {
            Self::Scope(scope) => Self::cgroup(&pid.to_string())
                .is_ok_and(|cgroup| cgroup.starts_with(scope.as_str())),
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

    /// What the watchdog signals for this tree: a cgroup kill file, or a
    /// process group ID.
    pub(super) fn target(&self) -> String {
        match self {
            Self::Scope(scope) => Self::kill_file(scope).to_string_lossy().into_owned(),
            Self::Group(group) => group.to_string(),
        }
    }

    pub(super) fn kill(&self) -> io::Result<()> {
        match self {
            Self::Scope(scope) => match fs::write(Self::kill_file(scope), "1") {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            },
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
            Self::Scope(scope) => Self::populated(scope),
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
