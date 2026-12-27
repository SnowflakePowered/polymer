use super::Controls;
use std::{io, process::Command};

impl Controls {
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
