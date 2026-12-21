use std::{
    io::{self, BufRead, BufReader},
    path::PathBuf,
    process::{Child, Command, Stdio},
};

#[cfg(target_os = "linux")]
use std::os::unix::process::CommandExt;
#[cfg(windows)]
use std::os::windows::{io::AsRawHandle, process::CommandExt};
#[cfg(windows)]
use windows::Win32::{
    Foundation::HANDLE,
    System::Threading::{CREATE_NO_WINDOW, WaitForSingleObject},
};

pub struct LifecycleWatcher {
    child: Child,
}

impl LifecycleWatcher {
    #[cfg(windows)]
    const SHUTDOWN_TIMEOUT_MS: u32 = 5_000;

    pub fn launch(bluetooth_adapter: Option<String>) -> io::Result<Self> {
        let executable = Self::executable()?;
        let mut command = Command::new(&executable);
        command
            .arg("--parent-pid")
            .arg(std::process::id().to_string())
            .args(
                bluetooth_adapter
                    .into_iter()
                    .flat_map(|adapter| ["--bluetooth-adapter".to_owned(), adapter]),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        #[cfg(windows)]
        command.creation_flags(CREATE_NO_WINDOW.0);
        #[cfg(target_os = "linux")]
        command.process_group(0);
        let mut child = command.spawn().map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("failed to launch {}: {error}", executable.display()),
            )
        })?;

        let mut response = String::new();
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("polymer-watcher did not expose its readiness pipe"))?;
        BufReader::new(stdout).read_line(&mut response)?;
        if response.trim_end() != "READY" {
            let status = child.try_wait()?;
            return Err(io::Error::other(format!(
                "polymer-watcher failed before it became ready{}",
                status.map_or_else(String::new, |status| format!(" ({status})"))
            )));
        }

        Ok(Self { child })
    }

    fn executable() -> io::Result<PathBuf> {
        let current = std::env::current_exe()?;
        Ok(current.with_file_name(format!("polymer-watcher{}", std::env::consts::EXE_SUFFIX)))
    }
}

impl Drop for LifecycleWatcher {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        #[cfg(windows)]
        {
            let process = HANDLE(self.child.as_raw_handle());
            unsafe { WaitForSingleObject(process, Self::SHUTDOWN_TIMEOUT_MS) };
        }
    }
}
