pub use polymer_consolestorage::installable::ModFormat;
use polymer_consolestorage::installable::{ModStack, ModStorage};
mod seal;
mod view;
use super::{GameCatalog, GameCatalogError as Error, ObjectPath};
use polymer_consolestorage::installable::{ModDepots, ModPack};
use serde_json::{Value as Json, json};
use std::{collections::BTreeMap, path::Path};
use turso::Value;
use uuid::Uuid;
pub use view::{PackRoot, PackView};

type Manifest = BTreeMap<String, String>;

impl GameCatalog {
    fn identify_pack(
        path: &Path,
        hint: Option<&str>,
        formats: &[ModFormat],
    ) -> Result<Option<ModPack>, Error> {
        if path.is_dir()
            && let Some(pack) =
                ModDepots::locate(path, hint).map_err(|e| Error::InvalidData(e.to_string()))?
        {
            return Ok(Some(pack));
        }
        for format in formats {
            if let Some(pack) = format
                .identify(path)
                .map_err(|e| Error::InvalidData(e.to_string()))?
            {
                return Ok(Some(pack));
            }
        }
        Ok(None)
    }

    fn collect_packs(
        root: &Path,
        hint: Option<&str>,
        formats: &[ModFormat],
    ) -> Result<Vec<ModPack>, Error> {
        let mut candidates = Vec::new();
        let mut walk = walkdir::WalkDir::new(root)
            .max_depth(7)
            .follow_links(false)
            .into_iter();
        let mut count = 0;
        while let Some(entry) = walk.next() {
            let entry = entry.map_err(std::io::Error::other)?;
            count += 1;
            if count > 50000 {
                return Err(Error::InvalidData("too many pack entries".into()));
            }
            if !entry.file_type().is_dir() && (!entry.file_type().is_file() || formats.is_empty()) {
                continue;
            }
            if let Some(pack) = Self::identify_pack(entry.path(), hint, formats)? {
                if entry.file_type().is_dir() {
                    walk.skip_current_dir()
                }
                candidates.push(pack)
            }
        }
        Ok(candidates)
    }

    pub async fn import_pack(
        &self,
        path: &Path,
        hint: Option<&str>,
    ) -> Result<Option<Json>, Error> {
        self.import_content(path, hint, &[]).await
    }

    pub async fn import_content(
        &self,
        path: &Path,
        hint: Option<&str>,
        formats: &[ModFormat],
    ) -> Result<Option<Json>, Error> {
        let image = if path.is_file() {
            let file = path.to_owned();
            tokio::task::spawn_blocking(move || {
                for depot in ModDepots::all() {
                    if let Some(root) = depot.handler.unpack(&file)? {
                        return Ok(Some((root, depot)));
                    }
                }
                Ok::<_, std::io::Error>(None)
            })
            .await
            .map_err(|e| Error::InvalidData(e.to_string()))??
        } else {
            None
        };
        let candidates = match &image {
            Some((root, depot)) => vec![
                depot
                    .pack(root.path(), hint)
                    .map_err(|e| Error::InvalidData(e.to_string()))?,
            ],
            None if !path.is_dir() && formats.is_empty() => return Ok(None),
            None => Self::collect_packs(path, hint, formats)?,
        };
        if candidates.is_empty() {
            return Ok(None);
        }
        let _lease = self.mod_lease(false).await?;
        let mut imports = Vec::new();
        let common = candidates[0]
            .root
            .ancestors()
            .find(|parent| candidates.iter().all(|pack| pack.root.starts_with(parent)))
            .unwrap_or(path)
            .to_owned();
        for pack in candidates {
            let edition = pack
                .root
                .strip_prefix(&common)
                .ok()
                .and_then(|relative| relative.components().next())
                .map(|c| c.as_os_str().to_string_lossy().into_owned());
            let descriptor = formats.iter().find(|d| d.id == pack.format);
            imports.push(self.publish_pack(pack, descriptor, path, edition).await?);
        }
        Ok(Some(json!({"kind":"mods","mods":imports})))
    }

    pub async fn matching_mods(&self, binary: Uuid) -> Result<Vec<Uuid>, Error> {
        let db = self.connection().await?;
        let mut rows = db
            .query(
                "SELECT platform,title_id,serial FROM binaries WHERE id=?1",
                [Self::id(binary)],
            )
            .await?;
        let row = rows
            .next()
            .await?
            .ok_or_else(|| Error::NotFound(binary.to_string()))?;
        let platform = row.get::<String>(0)?;
        let package = polymer_consolestorage::savegame::Package::new(row.get(2)?, row.get(1)?);
        drop(rows);
        let mut result = vec![];
        for depot in ModDepots::all().filter(|d| d.format.platforms.contains(&platform)) {
            let Some(target) = depot.handler.target(&package) else {
                continue;
            };
            let mut rows=db.query("SELECT p.mod_id FROM mod_packs p JOIN mods m ON m.id=p.mod_id WHERE m.format=?1 AND p.title=?2 ORDER BY p.mod_id",[depot.format.id.as_str(),&target]).await?;
            while let Some(row) = rows.next().await? {
                result.push(Self::uuid(row.get_value(0)?)?)
            }
        }
        Ok(result)
    }
}
