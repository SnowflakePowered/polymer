use crate::installable::DepotType;
use crate::nand::composition::{ComponentRevision, NandComposer};
use crate::{ArtifactComponent, Error};

pub(in crate::impls) struct VitaComposer;

impl VitaComposer {
    const SYSTEM: [(&'static str, &'static [&'static str]); 3] = [
        ("psv:firmware", &["vs0", "os0"]),
        ("psv:fonts", &["sa0"]),
        ("psv:preinstall", &["pd0"]),
    ];

    /// The system component that a PUP holding `partitions` installs.
    pub(in crate::impls::vita) fn system(partitions: &[&str]) -> ArtifactComponent {
        let index = if partitions.iter().any(|name| matches!(*name, "os0" | "vs0")) {
            0
        } else if partitions.contains(&"sa0") {
            1
        } else {
            2
        };
        let (id, partitions) = Self::SYSTEM[index];
        ArtifactComponent {
            id: id.into(),
            title: id.into(),
            root: partitions[0].into(),
        }
    }

    fn partitions(component: &ArtifactComponent) -> Option<&'static [&'static str]> {
        Self::SYSTEM
            .iter()
            .find(|(id, partitions)| {
                component.id == *id && component.title == *id && component.root == partitions[0]
            })
            .map(|(_, partitions)| *partitions)
    }

    fn validate_system(revision: &ComponentRevision) -> Result<(), Error> {
        let component = &revision.component;
        if Self::partitions(component).is_none()
            || revision.artifact.id() != component.id
            || !revision.metadata.is_null()
        {
            return Err(Error::HistoryConflict(
                "invalid Vita system component".into(),
            ));
        }
        Ok(())
    }

    fn validate_title(revision: &ComponentRevision) -> Result<(), Error> {
        let component = &revision.component;
        let artifact = &revision.artifact;
        if crate::impls::sony::TitleId::parse(&component.title).is_none() {
            return Err(Error::InvalidPath(component.title.clone()));
        }
        let expected = match artifact.depot_type() {
            DepotType::App => format!("ux0/app/{}", component.title),
            DepotType::AppUpdate => format!("ux0/patch/{}", component.title),
            DepotType::AppContent => {
                let prefix = format!("ux0/addcont/{}/", component.title);
                let suffix = component
                    .root
                    .strip_prefix(&prefix)
                    .filter(|suffix| !suffix.is_empty() && !suffix.contains('/'))
                    .ok_or_else(|| Error::InvalidPath(component.root.clone()))?;
                format!("{prefix}{suffix}")
            }
            _ => return Err(Error::Unsupported("Vita system component".into())),
        };
        if component.root != expected
            || component.id != expected
            || !artifact.id().starts_with(&format!("{}:", component.root))
            || !revision.metadata.is_null()
        {
            return Err(Error::HistoryConflict(
                "artifact does not match its component".into(),
            ));
        }
        Ok(())
    }
}

impl NandComposer for VitaComposer {
    fn validate(&self, revision: &ComponentRevision) -> Result<(), Error> {
        if revision.artifact.depot_type() == DepotType::System {
            Self::validate_system(revision)
        } else {
            Self::validate_title(revision)
        }
    }

    fn owns(&self, component: &ArtifactComponent, path: &str) -> bool {
        let license = format!("ux0/license/{}", component.title);
        let title = [component.root.as_str(), license.as_str()];
        let owned = if component.root.starts_with("ux0/app/") {
            &title[..]
        } else {
            &title[..1]
        };
        Self::partitions(component).unwrap_or(owned).iter().any(|partition| {
            path == *partition || path.starts_with(&format!("{partition}/"))
        })
    }

}
