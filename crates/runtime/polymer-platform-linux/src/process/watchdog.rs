use super::{Process, TreeMembership};
use std::{
    io::{self, Write},
    process::{Child, ChildStdin, Stdio},
    sync::{Arc, Mutex},
};

/// A shell in a scope of its own that learns each tree a launch starts, and
/// kills them all if Polymer dies without tearing the launch down, since its
/// end of the pipe then closes.
pub(crate) struct Watchdog {
    child: Child,
    input: Mutex<ChildStdin>,
}

impl Watchdog {
    const SCRIPT: &str = r#"while read -r target; do set -- "$@" "$target"; done
for target; do
  case $target in
    /*) echo 1 > "$target" ;;
    *) kill -KILL -- "-$target" ;;
  esac
done 2>/dev/null"#;

    pub fn start() -> io::Result<Arc<Self>> {
        let (mut child, _) = Process::start("sh", |command| {
            command
                .args(["-c", Self::SCRIPT, "polymer-watchdog"])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
        })?;
        let input = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("the watchdog has no input"))?;
        Ok(Arc::new(Self {
            child,
            input: Mutex::new(input),
        }))
    }

    pub(super) fn guard(&self, target: &str) {
        if let Err(error) = writeln!(self.input.lock().unwrap(), "{target}") {
            tracing::warn!(%error, "polymer: the guest watchdog could not be told about {target}");
        }
    }

    pub(super) fn guard_tree(&self, tree: &TreeMembership) {
        for target in tree.targets() {
            self.guard(&target);
        }
    }
}

/// Stops the watchdog without closing its input first, so a normal teardown
/// never reaches the kill loop and cannot signal a reused process group.
impl Drop for Watchdog {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
