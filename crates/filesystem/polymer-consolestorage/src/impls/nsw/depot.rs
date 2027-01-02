use super::SwitchLayout;
use crate::{
    installable::{Depot, DepotType, FileDepot, FileTitle, PackageAddon},
    keys::{KeyQuery, KeyReader},
    nand::NandLayout,
    savegame::Package as StoragePackage,
};
use nx_archive::{
    TitleDataExt,
    formats::{
        Keyset,
        cnmt::{Cnmt, ExtendedHeader, PackagedContentType},
        pfs0::Pfs0,
        xci::Xci,
    },
};
use std::{
    fs::File,
    io::{Read, Seek},
    path::Path,
};
use tokio::io::AsyncReadExt;

type Error = Box<dyn std::error::Error + Send + Sync>;

pub struct SwitchDepot(FileTitle);

impl From<SwitchDepot> for FileTitle {
    fn from(depot: SwitchDepot) -> Self {
        depot.0
    }
}

impl Depot for SwitchDepot {
    type Context = Option<Keyset>;

    fn open(path: &Path, context: Self::Context) -> Result<Self, crate::Error> {
        let (file, extension) = Self::probe(path)?;
        let keys =
            match extension {
                "nro" => None,
                _ => Some(context.ok_or_else(|| {
                    crate::Error::malformed("Switch keys", "missing metadata keys")
                })?),
            };
        Self::read(file, extension == "nsp", keys)
            .map(Self)
            .map_err(|e| crate::Error::malformed("Switch package", e.to_string()))
    }
}

impl FileDepot for SwitchDepot {
    fn extension(path: &Path) -> Result<&str, crate::Error> {
        Self::probe(path).map(|(_, extension)| extension)
    }
}

impl SwitchDepot {
    fn probe(path: &Path) -> Result<(File, &'static str), crate::Error> {
        let mut file = File::open(path).map_err(|e| crate::Error::io(path, e))?;
        let mut header = [0; 0x104];
        file.read_exact(&mut header)
            .map_err(|e| crate::Error::io(path, e))?;
        Ok((file, Self::container(&header)?))
    }

    pub(crate) async fn context(
        path: &Path,
        keys: &dyn KeyReader,
    ) -> Result<Option<Keyset>, crate::Error> {
        let mut file = tokio::fs::File::open(path)
            .await
            .map_err(|e| crate::Error::io(path, e))?;
        let mut header = [0; 0x104];
        file.read_exact(&mut header)
            .await
            .map_err(|e| crate::Error::io(path, e))?;
        if Self::container(&header)? == "nro" {
            return Ok(None);
        }
        Self::metadata_keys(keys)
            .await
            .map(Some)
            .map_err(|e| crate::Error::malformed("Switch keys", e))
    }

    fn container(header: &[u8; 0x104]) -> Result<&'static str, crate::Error> {
        if header.starts_with(b"PFS0") {
            Ok("nsp")
        } else if &header[16..20] == b"NRO0" {
            Ok("nro")
        } else if &header[0x100..] == b"HEAD" {
            Ok("xci")
        } else {
            Err(crate::Error::malformed(
                "Switch package",
                "unknown container".to_string(),
            ))
        }
    }

    async fn metadata_keys(keys: &dyn KeyReader) -> Result<Keyset, String> {
        let mut keyset = Keyset::default();
        for item in keys
            .list(&KeyQuery {
                namespace: Some("system".into()),
                title_id: None,
            })
            .await
            .map_err(|e| e.to_string())?
        {
            if item.identity.id != "header_key" && !item.identity.id.starts_with("key_area_key_") {
                continue;
            }
            let record = keys.read(&item.identity).await.map_err(|e| e.to_string())?;
            if item.identity.id == "header_key" {
                keyset.header_key_cache = record.bytes.as_slice().try_into().ok();
            }
            keyset.raw_keys.insert(item.identity.id, record.bytes);
        }
        if keyset.header_key().is_none() {
            return Err("Import valid prod.keys before importing Switch games.".into());
        }
        Ok(keyset)
    }

    fn read(mut file: File, nsp: bool, keys: Option<Keyset>) -> Result<FileTitle, Error> {
        let mut result = match keys {
            Some(keys) => tracing::dispatcher::with_default(&tracing::Dispatch::none(), || {
                Self::archive(&mut file, nsp, &keys)
            })?,
            None => FileTitle::default(),
        };
        let mut hash = blake3::Hasher::new();
        file.rewind()?;
        hash.update_reader(file)?;
        let digest = hash.finalize();
        result.digest = digest.to_hex().to_string();
        if result.application.is_none() && result.addons.is_empty() {
            let identity = u64::from_le_bytes(digest.as_bytes()[..8].try_into().unwrap());
            result.application = Some(format!(
                "{:016X}",
                0x0100_0000_0000_0000 | (identity & 0x0000_ffff_ffff_e000)
            ));
        }
        Ok(result)
    }

    fn archive(file: &mut File, nsp: bool, keys: &Keyset) -> Result<FileTitle, Error> {
        file.rewind()?;
        let oversized = |name: &str, size: u64| {
            (name.ends_with(".cnmt.nca") || name.ends_with(".cnmt")) && size > 16 << 20
        };
        let metadata = if nsp {
            let mut package = Pfs0::from_reader(&*file)?;
            if package.files.iter().any(|f| oversized(&f.name, f.size)) {
                return Err("oversized NSP metadata".into());
            }
            package.get_cnmts(keys, None)?
        } else {
            let mut card = Xci::new(file)?;
            let secure = card
                .open_secure_partition()?
                .ok_or("missing secure partition")?;
            if secure
                .list_files()?
                .iter()
                .any(|f| oversized(&f.name, f.size))
            {
                return Err("oversized XCI metadata".into());
            }
            card.get_cnmts(keys, None)?
        };
        let mut result = FileTitle::default();
        let mut application = None;
        for meta in metadata {
            Self::add(&mut result.addons, meta, &mut application)?;
        }
        if application.is_none() && result.addons.is_empty() {
            return Err("no application, update or DLC metadata found".into());
        }
        if let Some(id) = application {
            let metadata = StoragePackage::new(None, Some(format!("{id:016x}")));
            SwitchLayout::addon_title(&metadata).ok_or("invalid application ID")?;
            result.application = Some(format!("{id:016X}"));
            result.serial = result.application.clone();
        }
        Ok(result)
    }

    fn add(addons: &mut Vec<PackageAddon>, meta: Cnmt, app: &mut Option<u64>) -> Result<(), Error> {
        let id = meta.header.title_id;
        let (title, kind, member) = match &meta.extended_header {
            ExtendedHeader::Application(_) => {
                if app.replace(id).is_some() {
                    return Err(
                        "multiple applications in one container require title selection".into(),
                    );
                }
                return Ok(());
            }
            ExtendedHeader::Patch(patch) => (patch.application_id, DepotType::AppUpdate, None),
            ExtendedHeader::Addon(addon) => {
                let data = meta
                    .get_content_entry_by_type(PackagedContentType::Data)
                    .ok_or("DLC has no data entry")?;
                let content = u128::from_be_bytes(data.info.content_id);
                (
                    addon.application_id,
                    DepotType::AppContent,
                    Some(format!("/{content:032x}.nca")),
                )
            }
            _ => return Ok(()),
        };
        addons.push(PackageAddon {
            title: SwitchLayout::addon_title(&StoragePackage::new(
                None,
                Some(format!("{title:016x}")),
            ))
            .ok_or("invalid add-on application ID")?,
            id: format!("{id:016x}"),
            kind,
            version: meta.header.title_version,
            member,
        });
        Ok(())
    }
}
