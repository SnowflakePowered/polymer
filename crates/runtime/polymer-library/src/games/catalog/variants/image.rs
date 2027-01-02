use super::{Chain, Error, GameCatalog};
use polymer_patch::{Format, PatchOverlay};
use polymer_unarchive::{ZipEntry, ZipReader};
use std::{
    fs::File,
    io::{Read, Seek},
    path::{Path, PathBuf},
};

pub(super) struct Image {
    pub name: String,
    pub size: u64,
    pub digest: blake3::Hash,
}

impl Image {
    fn zip_source(path: &Path) -> Result<Option<(ZipReader, ZipEntry)>, Error> {
        let invalid = |e: polymer_unarchive::Error| Error::InvalidData(e.to_string());
        let mut zip = ZipReader::open(path, 4096).map_err(invalid)?;
        let mut candidates = zip.files().map_err(invalid)?.into_iter().filter(|entry| {
            let path = Path::new(&entry.path);
            !path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| {
                    ["txt", "nfo", "md"]
                        .iter()
                        .any(|doc| ext.eq_ignore_ascii_case(doc))
                })
        });
        Ok(match (candidates.next(), candidates.next()) {
            (Some(entry), None) => Some((zip, entry)),
            _ => None,
        })
    }

    fn source(path: &Path) -> Result<(String, File), Error> {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| Error::InvalidData("invalid ROM filename".into()))?;
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        {
            let mut options = File::options();
            options.read(true);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                options.share_mode(1);
            }
            return Ok((name.to_owned(), options.open(path)?));
        }
        let invalid = |e: polymer_unarchive::Error| Error::InvalidData(e.to_string());
        let Some((mut zip, entry)) = Self::zip_source(path)? else {
            return Err(Error::InvalidData(
                "patching requires exactly one ROM in the ZIP".into(),
            ));
        };
        let name = entry.path.rsplit('/').next().unwrap().to_owned();
        let mut file = tempfile::tempfile()?;
        zip.copy(&entry, &mut file, 16 << 30).map_err(invalid)?;
        file.rewind()?;
        Ok((name, file))
    }

    pub(super) fn mount_path(path: &Path, name: &str) -> PathBuf {
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        {
            path.join(name)
        } else {
            path.to_owned()
        }
    }

    pub(super) async fn build(
        catalog: &GameCatalog,
        path: PathBuf,
        chain: &Chain,
        fixed: bool,
    ) -> Result<(Self, PatchOverlay), Error> {
        let (name, mut view) = tokio::task::spawn_blocking(move || {
            let (name, file) = Self::source(&path)?;
            let view = PatchOverlay::from_reader::<dyn polymer_patch::PatchFormat>(file, vec![])
                .map_err(|e| Error::InvalidData(e.to_string()))?;
            Ok::<_, Error>((name, view))
        })
        .await
        .map_err(|e| Error::InvalidData(e.to_string()))??;
        let original = view.size();
        let mut remaining = 256usize << 20;
        for step in chain.steps.iter().filter(|s| !s.pack) {
            let bytes = catalog.patch_bytes(step.digest).await?;
            remaining = remaining
                .checked_sub(bytes.len())
                .ok_or_else(|| Error::InvalidData("patch chain exceeds memory limit".into()))?;
            view = tokio::task::spawn_blocking(move || {
                let patch = Format::parse(&bytes).map_err(|e| Error::InvalidData(e.to_string()))?;
                drop(bytes);
                view.push(patch)
                    .map_err(|e| Error::InvalidData(e.to_string()))?;
                if fixed && view.size() != original {
                    return Err(Error::InvalidData(
                        "a disc track patch must preserve size".into(),
                    ));
                }
                Ok::<_, Error>(view)
            })
            .await
            .map_err(|e| Error::InvalidData(e.to_string()))??;
        }
        tokio::task::spawn_blocking(move || {
            let size = view.size();
            let mut hash = blake3::Hasher::new();
            if !fixed {
                view.visit(0, size, |data| {
                    hash.update(data);
                })?;
            }
            Ok((
                Self {
                    name,
                    size,
                    digest: hash.finalize(),
                },
                view,
            ))
        })
        .await
        .map_err(|e| Error::InvalidData(e.to_string()))?
    }
}

impl GameCatalog {
    pub(in crate::games::catalog) fn patch_identity(
        path: &Path,
        sizes: &[u64],
    ) -> Result<Option<polymer_patch::Image>, Error> {
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
        {
            return Ok(
                Image::zip_source(path)?.map(|(_, entry)| polymer_patch::Image {
                    size: entry.size as usize,
                    crc32: entry.crc32,
                }),
            );
        }
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        if !sizes.contains(&size) {
            return Ok(None);
        }
        let mut hash = crc32fast::Hasher::new();
        let mut buf = [0; 65536];
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
        }
        Ok(Some(polymer_patch::Image {
            size: size as usize,
            crc32: hash.finalize(),
        }))
    }
}
