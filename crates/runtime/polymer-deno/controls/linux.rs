use super::{Controls, Unsubscribe};
use std::{
    io,
    process::{Command, Stdio},
    time::Duration,
};
use tokio::io::{AsyncBufReadExt, BufReader};

impl Controls {
    pub(super) fn listen(volume: bool) -> Option<Unsubscribe> {
        Self::monitor(
            if volume { None } else { Some("backlight") },
            move |restart| Self::changed(volume, restart),
        )
    }

    pub(super) fn watch_battery() -> Option<Unsubscribe> {
        Self::monitor(Some("power_supply"), |_| Self::status_changed(false))
    }

    fn monitor(
        subsystem: Option<&str>,
        changed: impl Fn(bool) + Send + 'static,
    ) -> Option<Unsubscribe> {
        let mut command = tokio::process::Command::new(if subsystem.is_some() {
            "udevadm"
        } else {
            "pactl"
        });
        if let Some(name) = subsystem {
            command.args(["monitor", "--kernel", &format!("--subsystem-match={name}")]);
        } else {
            command.arg("subscribe");
        }
        let volume = subsystem.is_none();
        let mut child = command
            .env("LC_ALL", "C")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .ok()?;
        let mut lines = BufReader::new(child.stdout.take()?).lines();
        let task = tokio::spawn(async move {
            while let Ok(Some(line)) = lines.next_line().await {
                let relevant = if volume {
                    line.contains(" on sink ") || line.contains(" on server ")
                } else {
                    line.starts_with("KERNEL")
                };
                if relevant {
                    changed(false);
                }
            }
            drop(child);
            tokio::time::sleep(Duration::from_secs(5)).await;
            changed(true);
        });
        Some(Box::new(move || task.abort()))
    }

    pub(super) fn volume(value: Option<f32>) -> io::Result<f32> {
        Self::sink("wpctl", "@DEFAULT_AUDIO_SINK@", "volume", value)
            .or_else(|_| Self::sink("pactl", "@DEFAULT_SINK@", "sink-volume", value))
    }

    fn sink(tool: &str, device: &str, control: &str, value: Option<f32>) -> io::Result<f32> {
        if let Some(level) = value {
            let output = Command::new(tool)
                .args([
                    &format!("set-{control}"),
                    device,
                    &format!("{:.0}%", level * 100.),
                ])
                .output()?;
            if !output.status.success() {
                return Err(io::Error::other(
                    String::from_utf8_lossy(&output.stderr).into_owned(),
                ));
            }
        }
        let output = Command::new(tool)
            .env("LC_ALL", "C")
            .args([&format!("get-{control}"), device])
            .output()?;
        let text = String::from_utf8_lossy(&output.stdout);
        let mut words = text.split_whitespace();
        let level = if tool == "wpctl" {
            words.nth(1).and_then(|v| v.parse::<f32>().ok())
        } else {
            words
                .find_map(|v| v.strip_suffix('%')?.parse::<f32>().ok())
                .map(|v| v / 100.)
        };
        level
            .map(|v| v.clamp(0., 1.))
            .ok_or_else(|| io::Error::other("No default audio sink"))
    }
}
