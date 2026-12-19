use std::{
    ffi::{OsStr, OsString},
    io::{self, Read},
    path::{Path, PathBuf},
    process::Command,
};

/// A Flatpak bundle installed into Polymer's own Flatpak installation, so it
/// never replaces the user's copy of the same application.
pub(super) struct FlatpakApp {
    application: String,
    installation: PathBuf,
}

impl FlatpakApp {
    const HEADER: usize = 64 * 1024;

    pub(super) fn install(bundle: &Path) -> io::Result<Option<Self>> {
        if bundle.extension() != Some(OsStr::new("flatpak")) {
            return Ok(None);
        }
        let reference = Self::reference(bundle)?;
        let [_, application, architecture, _] = reference.split('/').collect::<Vec<_>>()[..] else {
            return Err(Self::invalid("the bundle names no application"));
        };
        if architecture != std::env::consts::ARCH {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Linux guests must match the host architecture",
            ));
        }
        let app = Self {
            application: application.to_owned(),
            installation: Self::installation()?,
        };
        app.ensure_installed(bundle)?;
        Ok(Some(app))
    }

    fn reference(bundle: &Path) -> io::Result<String> {
        let mut header = Vec::with_capacity(Self::HEADER);
        std::fs::File::open(bundle)?
            .take(Self::HEADER as u64)
            .read_to_end(&mut header)?;
        let start = header
            .windows(4)
            .position(|window| window == b"app/")
            .ok_or_else(|| Self::invalid("the bundle has no application reference"))?;
        let length = header[start..]
            .iter()
            .position(|byte| *byte == 0)
            .ok_or_else(|| Self::invalid("the bundle reference is truncated"))?;
        String::from_utf8(header[start..start + length].to_vec())
            .map_err(|_| Self::invalid("the bundle reference is not UTF-8"))
    }

    fn installation() -> io::Result<PathBuf> {
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/share")))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))?;
        Ok(data.join("polymer/flatpak"))
    }

    fn ensure_installed(&self, bundle: &Path) -> io::Result<()> {
        let stamp = self.installation.join("polymer").join(&self.application);
        let identity = format!(
            "{}\n{}",
            bundle.file_name().unwrap_or_default().to_string_lossy(),
            std::fs::metadata(bundle)?.len()
        );
        if std::fs::read_to_string(&stamp).is_ok_and(|installed| installed == identity) {
            return Ok(());
        }
        tracing::info!(application = %self.application, "polymer: installing Flatpak bundle");
        let output = self
            .flatpak()
            .args(["install", "--user", "--noninteractive", "--assumeyes"])
            .args(["--reinstall", "--bundle"])
            .arg(bundle)
            .output()?;
        if !output.status.success() {
            return Err(io::Error::other(format!(
                "flatpak install failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        std::fs::create_dir_all(stamp.parent().unwrap_or(&self.installation))?;
        std::fs::write(stamp, identity)
    }

    fn flatpak(&self) -> Command {
        let mut command = Command::new("flatpak");
        command.env("FLATPAK_USER_DIR", &self.installation);
        command
    }

    /// Configures `flatpak run` for the application. Each grant is exposed at
    /// its host path; Flatpak clears loader variables it inherits, so the
    /// guest environment is passed explicitly.
    pub(super) fn configure(
        &self,
        command: &mut Command,
        grants: &[(PathBuf, bool)],
        environment: &[(OsString, OsString)],
        working_directory: Option<&Path>,
        arguments: &[String],
    ) {
        command
            .env("FLATPAK_USER_DIR", &self.installation)
            .envs(environment.iter().cloned())
            .args([
                "run",
                "--user",
                "--socket=x11",
                "--nosocket=wayland",
                "--device=dri",
            ]);
        for (path, writable) in grants {
            let mut grant = OsString::from("--filesystem=");
            grant.push(path);
            if !writable {
                grant.push(":ro");
            }
            command.arg(grant);
        }
        for (key, value) in environment {
            let mut variable = OsString::from("--env=");
            variable.push(key);
            variable.push("=");
            variable.push(value);
            command.arg(variable);
        }
        if let Some(directory) = working_directory {
            let mut cwd = OsString::from("--cwd=");
            cwd.push(directory);
            command.arg(cwd);
        }
        command.arg(&self.application).args(arguments);
    }

    fn invalid(message: &str) -> io::Error {
        io::Error::new(io::ErrorKind::InvalidData, message.to_owned())
    }
}
