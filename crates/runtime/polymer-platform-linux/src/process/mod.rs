mod tree;
mod watchdog;

use polymer_platform::{ProcessExit, ProcessExitReceiver};
use rustix::process::{Pid, WaitId, WaitIdOptions};
use std::{
    io,
    os::unix::process::CommandExt,
    process::{Child, Command},
    sync::{Arc, Mutex, mpsc},
    thread::JoinHandle,
    time::{Duration, Instant},
};
pub(crate) use tree::TreeMembership;
pub(crate) use watchdog::Watchdog;

type ExitResult = Result<ProcessExit, (io::ErrorKind, String)>;

#[derive(Default)]
struct State {
    exit: Option<ExitResult>,
    subscribers: Vec<mpsc::Sender<io::Result<ProcessExit>>>,
}

/// A supervised process tree, reported to a watchdog for as long as it runs.
pub(crate) struct Process {
    child: Child,
    tree: TreeMembership,
    watchdog: Arc<Watchdog>,
    state: Arc<Mutex<State>>,
    threads: Vec<JoinHandle<()>>,
    reaped: bool,
}

impl Process {
    const SCOPE_TIMEOUT: Duration = Duration::from_secs(5);
    const EXIT_TIMEOUT: Duration = Duration::from_secs(10);
    const FOLLOW_INTERVAL: Duration = Duration::from_millis(250);

    pub fn spawn(
        program: &str,
        watchdog: &Arc<Watchdog>,
        configure: impl Fn(&mut Command),
    ) -> io::Result<Self> {
        let (child, tree) = Self::start(program, configure)?;
        watchdog.guard_tree(&tree);
        let mut process = Self {
            child,
            tree,
            watchdog: watchdog.clone(),
            state: Arc::new(Mutex::new(State::default())),
            threads: Vec::new(),
            reaped: false,
        };
        process.threads.push(process.waiter()?);
        if matches!(process.tree, TreeMembership::Scopes(_)) {
            process.threads.push(process.follower()?);
        }
        Ok(process)
    }

    /// Starts `program` in its own systemd scope, or in its own process group
    /// where no systemd user manager, or one older than 254, is available.
    /// Either way it leaves Polymer's process group, so terminal signals do
    /// not reach it. systemd-run would otherwise expand `$` in arguments.
    pub(super) fn start(
        program: &str,
        configure: impl Fn(&mut Command),
    ) -> io::Result<(Child, TreeMembership)> {
        let mut scoped = Command::new("systemd-run");
        scoped
            .args(["--user", "--scope", "--quiet", "--collect"])
            .arg("--expand-environment=no")
            .arg("--")
            .arg(program)
            .process_group(0);
        configure(&mut scoped);
        let scope = scoped
            .spawn()
            .and_then(|mut child| Self::enter_scope(&mut child).map(|scope| (child, scope)));
        match scope {
            Ok((child, scope)) => Ok((
                child,
                TreeMembership::Scopes(Arc::new(Mutex::new(vec![scope]))),
            )),
            Err(error) => {
                tracing::warn!(%error, "polymer: starting {program} outside a systemd scope");
                let mut command = Command::new(program);
                configure(&mut command);
                let child = command.process_group(0).spawn()?;
                let group = TreeMembership::Group(child.id());
                Ok((child, group))
            }
        }
    }

    /// Waits for systemd-run to move itself into its new scope and returns
    /// that scope's cgroup. Stops systemd-run on failure, so the fallback
    /// launch never runs alongside it.
    fn enter_scope(child: &mut Child) -> io::Result<String> {
        let scope = Self::await_scope(child);
        if scope.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        scope
    }

    /// Reads the cgroup before checking for exit, without reaping, so a
    /// command that finishes at once is still seen in its scope.
    fn await_scope(child: &Child) -> io::Result<String> {
        let own = TreeMembership::cgroup("self")?;
        let pid = Pid::from_child(child);
        let deadline = Instant::now() + Self::SCOPE_TIMEOUT;
        while Instant::now() < deadline {
            match TreeMembership::cgroup(&child.id().to_string()) {
                Ok(current) if current != own => return Ok(current),
                _ => {}
            }
            let exited = rustix::process::waitid(
                WaitId::Pid(pid),
                WaitIdOptions::EXITED | WaitIdOptions::NOWAIT | WaitIdOptions::NOHANG,
            )?;
            if exited.is_some() {
                return Err(io::Error::other(
                    "systemd-run exited before its command started",
                ));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "systemd-run did not create a scope",
        ))
    }

    fn waiter(&self) -> io::Result<JoinHandle<()>> {
        let pid = Pid::from_child(&self.child);
        let state = self.state.clone();
        std::thread::Builder::new()
            .name("polymer-linux-process-wait".into())
            .spawn(move || {
                let result = Self::wait_exit(pid);
                let mut state = state.lock().unwrap();
                for subscriber in state.subscribers.drain(..) {
                    let _ = subscriber.send(
                        result
                            .clone()
                            .map_err(|(kind, message)| io::Error::new(kind, message)),
                    );
                }
                state.exit = Some(result);
            })
    }

    /// Tracks the scopes the leader moves into until it exits.
    fn follower(&self) -> io::Result<JoinHandle<()>> {
        let leader = self.id();
        let tree = self.tree.clone();
        let watchdog = self.watchdog.clone();
        let state = self.state.clone();
        std::thread::Builder::new()
            .name("polymer-linux-process-follow".into())
            .spawn(move || {
                while state.lock().unwrap().exit.is_none() {
                    tree.follow(leader, &watchdog);
                    std::thread::sleep(Self::FOLLOW_INTERVAL);
                }
            })
    }

    /// Leaves the leader unreaped, so its PID, group ID and cgroup stay
    /// readable until `terminate` has signalled the tree.
    fn wait_exit(pid: Pid) -> ExitResult {
        loop {
            match rustix::process::waitid(
                WaitId::Pid(pid),
                WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
            ) {
                Ok(Some(status)) => {
                    return Ok(match status.exit_status() {
                        Some(code) => ProcessExit::Exited { code: code as u32 },
                        None => ProcessExit::Signaled {
                            signal: status.terminating_signal().unwrap_or_default(),
                        },
                    });
                }
                Ok(None) | Err(rustix::io::Errno::INTR) => continue,
                Err(error) => {
                    let error = io::Error::from(error);
                    return Err((error.kind(), error.to_string()));
                }
            }
        }
    }

    pub fn id(&self) -> u32 {
        self.child.id()
    }

    pub fn membership(&self) -> TreeMembership {
        self.tree.clone()
    }

    pub fn subscribe(&self) -> ProcessExitReceiver {
        let (sender, receiver) = mpsc::channel();
        let mut state = self.state.lock().unwrap();
        match &state.exit {
            Some(exit) => {
                let _ = sender.send(
                    exit.clone()
                        .map_err(|(kind, message)| io::Error::new(kind, message)),
                );
            }
            None => state.subscribers.push(sender),
        }
        receiver
    }

    pub fn terminate(&mut self) -> io::Result<()> {
        if self.reaped {
            return Ok(());
        }
        self.tree.follow(self.id(), &self.watchdog);
        self.tree.kill()?;
        for thread in self.threads.drain(..) {
            thread
                .join()
                .map_err(|_| io::Error::other("a process supervisor panicked"))?;
        }
        let deadline = Instant::now() + Self::EXIT_TIMEOUT;
        while self.tree.alive()? {
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "process tree has not exited",
                ));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.child.wait()?;
        self.reaped = true;
        Ok(())
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.terminate();
    }
}
