use plist::Value;
use sha1::{Digest, Sha1};
use std::{
    error::Error,
    ffi::OsString,
    fs,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    time::SystemTime,
};

type LaunchResult<T> = Result<T, Box<dyn Error>>;

const PROFILE_DIRECTORIES: [&str; 2] = [
    "Library/Developer/Xcode/UserData/Provisioning Profiles",
    "Library/MobileDevice/Provisioning Profiles",
];

#[derive(Clone)]
struct Profile {
    path: PathBuf,
    team: String,
    certificates: Vec<String>,
}

impl Profile {
    fn load(path: &Path, identifier: &str, capability: &str) -> Option<Self> {
        let bytes = fs::read(path).ok()?;
        let start = bytes.windows(5).position(|window| window == b"<?xml")?;
        let end = bytes.windows(8).rposition(|window| window == b"</plist>")? + 8;
        let value = Value::from_reader_xml(&bytes[start..end]).ok()?;
        let profile = value.as_dictionary()?;
        let expiration: SystemTime = profile.get("ExpirationDate")?.as_date()?.into();
        let team = profile
            .get("TeamIdentifier")?
            .as_array()?
            .first()?
            .as_string()?
            .to_owned();
        let entitlements = profile.get("Entitlements")?.as_dictionary()?;
        let authorized = expiration > SystemTime::now()
            && entitlements
                .get("com.apple.application-identifier")?
                .as_string()?
                == format!("{team}.{identifier}")
            && entitlements
                .get(&format!("com.apple.developer.fskit.{capability}"))?
                .as_boolean()?;
        let certificates = profile
            .get("DeveloperCertificates")?
            .as_array()?
            .iter()
            .filter_map(Value::as_data)
            .map(|der| {
                Sha1::digest(der)
                    .iter()
                    .map(|byte| format!("{byte:02X}"))
                    .collect()
            })
            .collect();
        authorized.then(|| Self {
            path: path.to_owned(),
            team,
            certificates,
        })
    }
}

struct Signing {
    identity: String,
    host: Profile,
    extension: Profile,
}

impl Signing {
    fn discover() -> LaunchResult<Self> {
        let home = PathBuf::from(std::env::var_os("HOME").ok_or("HOME is not set")?);
        let identities = Command::new("security")
            .args(["find-identity", "-v", "-p", "codesigning"])
            .output()?;
        let identities = String::from_utf8(identities.stdout)?;
        let paths: Vec<PathBuf> = PROFILE_DIRECTORIES
            .iter()
            .filter_map(|directory| fs::read_dir(home.join(directory)).ok())
            .flatten()
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .collect();
        let extensions: Vec<Profile> = paths
            .iter()
            .filter_map(|path| Profile::load(path, "gg.polymer.filesystem", "fsmodule"))
            .collect();
        paths
            .iter()
            .filter_map(|path| Profile::load(path, "gg.polymer", "mount"))
            .find_map(|host| {
                let (extension, identity) = extensions
                    .iter()
                    .filter(|extension| extension.team == host.team)
                    .find_map(|extension| {
                        host.certificates
                            .iter()
                            .find(|certificate| {
                                extension.certificates.contains(certificate)
                                    && identities.contains(certificate.as_str())
                            })
                            .map(|identity| (extension, identity.clone()))
                    })?;
                Some(Self {
                    identity,
                    extension: extension.clone(),
                    host,
                })
            })
            .ok_or_else(|| {
                "no installed signing identity matches unexpired FSKit provisioning profiles for gg.polymer and gg.polymer.filesystem".into()
            })
    }
}

pub struct Launcher {
    workspace: PathBuf,
    output: PathBuf,
}

impl Launcher {
    pub fn new() -> LaunchResult<Self> {
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()?;
        Ok(Self {
            output: workspace.join("target/macos/gui"),
            workspace,
        })
    }

    pub fn run(self, arguments: impl IntoIterator<Item = OsString>) -> LaunchResult<()> {
        let signing = Signing::discover()?;
        Self::check(
            Command::new(self.workspace.join("bins/polymer-gui/macos/build.sh"))
                .arg(&signing.identity)
                .arg(&signing.host.path)
                .arg(&signing.extension.path)
                .arg(&self.output),
        )?;
        Self::check(&mut Command::new(
            self.workspace
                .join("crates/runtime/polymer-ipc/macos/install-broker.sh"),
        ))?;
        let bundle = self.output.join("Polymer.app");
        self.register(&bundle.join("Contents/Extensions/PolymerFilesystem.appex"))?;
        Err(Command::new(bundle.join("Contents/MacOS/polymer-gui"))
            .args(arguments)
            .exec()
            .into())
    }

    fn register(&self, extension: &Path) -> LaunchResult<()> {
        let mut digest = Sha1::new();
        for file in [
            "Contents/Info.plist",
            "Contents/MacOS/PolymerFilesystem",
            "Contents/_CodeSignature/CodeResources",
        ] {
            digest.update(fs::read(extension.join(file))?);
        }
        let digest: String = digest
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let stamp = self.output.join("extension.registered");
        let listing = Command::new("pluginkit")
            .args(["-m", "-A", "-D", "-v", "-i", "gg.polymer.filesystem"])
            .output()?;
        let path = extension.to_string_lossy();
        let enabled = String::from_utf8_lossy(&listing.stdout)
            .lines()
            .any(|line| line.starts_with('+') && line.ends_with(&*path));
        if enabled && fs::read_to_string(&stamp).is_ok_and(|registered| registered == digest) {
            return Ok(());
        }
        Self::check(Command::new("pluginkit").arg("-a").arg(extension))?;
        Self::check(Command::new("pluginkit").args(["-e", "use", "-i", "gg.polymer.filesystem"]))?;
        fs::write(stamp, digest)?;
        Ok(())
    }

    fn check(command: &mut Command) -> LaunchResult<()> {
        let status = command.status()?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("{command:?} failed with {status}").into())
        }
    }
}
