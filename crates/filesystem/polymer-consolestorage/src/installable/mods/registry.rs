use super::{ModFormat, ModHandler, ModPack};
use crate::{
    Error,
    impls::{ctr, nsw::SwitchLayout, ps3, wii, wiiu::nand::WiiULayout},
    nand::NandLayout,
    savegame::Package,
};
use regex::Regex;
use serde::{Deserialize, Deserializer, de::Error as _};
use std::{path::Path, sync::LazyLock};

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Root {
    directory: Option<String>,
    file: Option<String>,
    absent: Option<String>,
    ancestor: Option<String>,
    depth: Option<usize>,
    #[serde(default)]
    or_hint: bool,
    #[serde(default)]
    require_entrypoint: bool,
    name: Option<String>,
}

impl Root {
    fn matches(&self, path: &Path, hinted: bool) -> bool {
        self.name.as_ref().is_none_or(|name| {
            path.file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
        }) && self
            .directory
            .as_ref()
            .is_none_or(|dir| path.join(dir).is_dir())
            && self
                .file
                .as_ref()
                .is_none_or(|file| path.join(file).is_file())
            && self
                .absent
                .as_ref()
                .is_none_or(|name| !path.join(name).exists())
            && self.ancestor.as_ref().is_none_or(|name| {
                (self.or_hint && hinted)
                    || path
                        .ancestors()
                        .take(self.depth.unwrap_or(1))
                        .any(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name)))
            })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModDepot {
    #[serde(flatten)]
    pub format: ModFormat,
    roots: Vec<Root>,
    #[serde(default, deserialize_with = "ModDepot::pattern")]
    include: Option<Regex>,
    #[serde(default, deserialize_with = "ModDepot::pattern")]
    exclude: Option<Regex>,
    #[serde(default)]
    require_title: bool,
    binds: Option<String>,
    pub device: Option<String>,
    entrypoint_group: Option<String>,
    #[serde(deserialize_with = "ModDepot::handler")]
    pub handler: &'static dyn ModHandler,
}

impl ModDepot {
    fn pattern<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Regex>, D::Error> {
        Regex::new(&String::deserialize(d)?)
            .map(Some)
            .map_err(D::Error::custom)
    }

    fn handler<'de, D: Deserializer<'de>>(d: D) -> Result<&'static dyn ModHandler, D::Error> {
        match String::deserialize(d)?.as_str() {
            "sdcard" => Ok(&wii::depots::SdPack),
            "riivolution" => Ok(&wii::depots::riivolution::Riivolution),
            "wiiu" => Ok(&WiiULayout),
            "usrdir" => Ok(&ps3::depots::usrdir::UsrDir),
            "ctr" => Ok(&ctr::depots::layered::CtrMods),
            "switch" => Ok(&SwitchLayout),
            "files" => Ok(&Files),
            name => Err(D::Error::custom(format!("unknown mod handler {name}"))),
        }
    }

    fn is_root(&self, path: &Path, hint: Option<&str>) -> bool {
        let hinted = hint.is_some_and(|id| self.format.platforms.iter().any(|p| p == id));
        self.roots.iter().any(|rule| {
            rule.matches(path, hinted)
                && (!rule.require_entrypoint || self.handler.entrypoint(path).is_some())
        }) && self.handler.probe(path)
    }

    pub fn accepts(&self, name: &str) -> bool {
        self.include
            .as_ref()
            .is_none_or(|pattern| pattern.is_match(name))
            && !self
                .exclude
                .as_ref()
                .is_some_and(|pattern| pattern.is_match(name))
    }

    pub fn group(&self, has_entrypoint: bool) -> Option<&str> {
        if has_entrypoint && self.entrypoint_group.is_some() {
            return self.entrypoint_group.as_deref();
        }
        self.format.group.as_deref()
    }

    pub fn pack(&self, path: &Path, hint: Option<&str>) -> Result<ModPack, Error> {
        let title = self.handler.title(path)?;
        if self.require_title && title.is_none() {
            return Err(Error::Unsupported(format!(
                "missing {} title ID",
                self.format.id
            )));
        }
        Ok(ModPack {
            entrypoint: self.handler.entrypoint(path),
            format: self.format.id.clone(),
            platform: self
                .format
                .platforms
                .iter()
                .find(|p| Some(p.as_str()) == hint)
                .or_else(|| self.format.platforms.first())
                .cloned(),
            title,
            root: path.to_owned(),
        })
    }

    fn resolve(&'static self, platform: &str) -> Option<&'static Self> {
        ModDepots::all().find(|d| {
            (d.format.id == self.format.id || d.binds.as_ref() == Some(&self.format.id))
                && d.format.platforms.iter().any(|p| p == platform)
        })
    }
}

struct Files;
impl ModHandler for Files {}

impl<L: NandLayout> ModHandler for L {
    fn title(&self, path: &Path) -> Result<Option<String>, Error> {
        ModPack::nand_title::<L>(path)
    }
    fn target(&self, package: &Package) -> Option<String> {
        L::addon_title(package)
    }
}

#[derive(Deserialize)]
pub struct ModDepots {
    formats: Vec<ModDepot>,
}

impl ModDepots {
    fn registry() -> &'static [ModDepot] {
        static REGISTRY: LazyLock<ModDepots> = LazyLock::new(|| {
            let mut registry: ModDepots =
                toml::from_str(include_str!("formats.toml")).expect("embedded mod formats");
            for depot in &mut registry.formats {
                depot.format.provider = "host".into();
            }
            registry
        });
        &REGISTRY.formats
    }

    pub fn all() -> impl Iterator<Item = &'static ModDepot> {
        Self::registry()
            .iter()
            .filter(|d| !d.format.platforms.is_empty())
    }

    pub fn get(format: &str) -> Option<&'static ModDepot> {
        Self::registry().iter().find(|d| d.format.id == format)
    }

    pub fn is_root(path: &Path) -> bool {
        Self::registry().iter().any(|d| d.is_root(path, None))
    }

    pub fn locate(path: &Path, hint: Option<&str>) -> Result<Option<ModPack>, Error> {
        let Some(mut depot) = Self::registry().iter().find(|d| d.is_root(path, hint)) else {
            return Ok(None);
        };
        if depot.format.platforms.is_empty()
            && let Some(platform) = hint
        {
            depot = depot
                .resolve(platform)
                .ok_or_else(|| Error::Unsupported(platform.into()))?;
        }
        depot.pack(path, hint).map(Some)
    }

    pub fn target(
        format: &str,
        platform: &str,
        title: Option<String>,
        serial: Option<String>,
    ) -> Option<(&'static str, String)> {
        let depot = Self::get(format)?.resolve(platform)?;
        Some((
            &depot.format.id,
            depot.handler.target(&Package::new(serial, title))?,
        ))
    }
}
