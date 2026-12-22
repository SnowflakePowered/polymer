use crate::java::Java;
use polymer_platform::{ProcessExit, ProcessExitReceiver};
use rustix::{
    event::{PollFd, PollFlags, poll},
    process::Pid,
};
use std::{
    io,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    sync::{Arc, Condvar, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

/// A guest slot's process, which Polymer did not fork: its exit is observed
/// through a pidfd and its reason read from `ApplicationExitInfo`.
pub(crate) struct Process {
    pid: Pid,
    descriptor: Arc<OwnedFd>,
    exit: Arc<(Mutex<Exit>, Condvar)>,
}

#[derive(Default)]
struct Exit {
    status: Option<Result<ProcessExit, String>>,
    subscribers: Vec<mpsc::Sender<io::Result<ProcessExit>>>,
}

impl Process {
    const RECORD_WAIT: Duration = Duration::from_secs(2);

    /// The running process named `name`, other than `excluded`.
    pub(crate) fn find(name: &str, excluded: Option<i32>, timeout: Duration) -> io::Result<i32> {
        let deadline = Instant::now() + timeout;
        loop {
            for entry in std::fs::read_dir("/proc")?.flatten() {
                let Some(pid) = entry.file_name().to_str().and_then(|name| name.parse::<i32>().ok()) else {
                    continue;
                };
                let Ok(command) = std::fs::read(entry.path().join("cmdline")) else {
                    continue;
                };
                if command.split(|byte| *byte == 0).next() == Some(name.as_bytes()) && Some(pid) != excluded {
                    return Ok(pid);
                }
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(io::ErrorKind::TimedOut, format!("{name} did not start")));
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    pub(crate) fn watch(pid: i32) -> io::Result<Self> {
        let pid = Pid::from_raw(pid).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: `pidfd_open` takes a PID and flags, and returns a new descriptor or -1.
        let descriptor = match unsafe { libc::syscall(libc::SYS_pidfd_open, pid.as_raw_nonzero().get(), 0) } {
            -1 => return Err(io::Error::last_os_error()),
            descriptor => Arc::new(unsafe { OwnedFd::from_raw_fd(descriptor as i32) }),
        };
        let exit = Arc::new((Mutex::new(Exit::default()), Condvar::new()));
        let observed = exit.clone();
        let watched = descriptor.clone();
        thread::Builder::new().name("polymer-guest-exit".into()).spawn(move || {
            let mut descriptors = [PollFd::new(&*watched, PollFlags::IN)];
            while let Err(rustix::io::Errno::INTR) = poll(&mut descriptors, None) {}
            let status = Self::reason(pid.as_raw_nonzero().get());
            let (lock, ready) = &*observed;
            let mut exit = lock.lock().expect("exit state is never poisoned");
            for subscriber in exit.subscribers.drain(..) {
                let _ = subscriber.send(status.clone().map_err(io::Error::other));
            }
            exit.status = Some(status);
            ready.notify_all();
        })?;
        Ok(Self { pid, descriptor, exit })
    }

    fn reason(pid: i32) -> Result<ProcessExit, String> {
        let deadline = Instant::now() + Self::RECORD_WAIT;
        loop {
            match Java::exit(pid) {
                Ok(Some(exit)) => return Ok(exit),
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
                Ok(None) => return Err(format!("Android recorded no exit reason for guest {pid}")),
                Err(error) => return Err(error.to_string()),
            }
        }
    }

    pub(crate) fn id(&self) -> u32 {
        self.pid.as_raw_nonzero().get() as u32
    }

    pub(crate) fn subscribe(&self) -> ProcessExitReceiver {
        let (sender, receiver) = mpsc::channel();
        let mut exit = self.exit.0.lock().expect("exit state is never poisoned");
        match &exit.status {
            Some(status) => {
                let _ = sender.send(status.clone().map_err(io::Error::other));
            }
            None => exit.subscribers.push(sender),
        }
        receiver
    }

    pub(crate) fn terminate(&self) -> io::Result<()> {
        let (lock, ready) = &*self.exit;
        let exit = lock.lock().expect("exit state is never poisoned");
        if exit.status.is_some() {
            return Ok(());
        }
        // SAFETY: `pidfd_send_signal` takes the process's descriptor, a signal, no info and no flags.
        let sent = unsafe { libc::syscall(libc::SYS_pidfd_send_signal, self.descriptor.as_raw_fd(), libc::SIGKILL, std::ptr::null::<libc::siginfo_t>(), 0) };
        if sent == -1 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(libc::ESRCH) {
                return Err(error);
            }
        }
        let (exit, _) = ready
            .wait_timeout_while(exit, Self::RECORD_WAIT * 2, |exit| exit.status.is_none())
            .expect("exit state is never poisoned");
        match exit.status {
            Some(_) => Ok(()),
            None => Err(io::Error::new(io::ErrorKind::TimedOut, "guest did not exit")),
        }
    }
}
