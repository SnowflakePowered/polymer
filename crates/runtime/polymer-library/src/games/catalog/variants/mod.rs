mod image;
mod write;

use super::{GameCatalog, GameCatalogError as Error, Launchable, LaunchableUri};
use image::Image;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VariantDisc {
    pub base: Uuid,
    pub steps: Vec<Uuid>,
    #[serde(default)]
    pub options: BTreeMap<Uuid, serde_json::Value>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VariantInfo {
    pub binary_id: Uuid,
    pub root: Uuid,
    pub base_binary: Uuid,
    pub base: Option<Uuid>,
    pub save_key: String,
    pub chain: String,
    pub steps: Vec<Uuid>,
    #[serde(default)]
    pub options: BTreeMap<Uuid, serde_json::Value>,
    pub filename: String,
    pub byte_length: u64,
    #[serde(skip)]
    digest: Vec<u8>,
}

struct Step {
    id: Uuid,
    digest: blake3::Hash,
    lineage: Uuid,
    pack: bool,
    fixed_disc: bool,
    options: serde_json::Value,
}

struct Chain {
    steps: Vec<Step>,
    hash: blake3::Hash,
}

struct PreparedDisc {
    base: Launchable,
    chain: Chain,
    image: Option<Image>,
}

impl GameCatalog {
    async fn chain(
        &self,
        platform: &str,
        ids: &[Uuid],
        options: &BTreeMap<Uuid, serde_json::Value>,
    ) -> Result<Chain, Error> {
        let db = self.connection().await?;
        let mut steps = Vec::new();
        let mut encoding = Vec::new();
        for id in ids {
            let mut rows=db.query("SELECT format,content_blake3,lineage,EXISTS(SELECT 1 FROM mod_packs WHERE mod_id=mods.id) FROM mods WHERE id=?1",[Self::id(*id)]).await?;
            let row = rows
                .next()
                .await?
                .ok_or_else(|| Error::NotFound(id.to_string()))?;
            let digest = blake3::Hash::from_bytes(
                Self::optional_digest(row.get_value(1)?)?
                    .ok_or_else(|| Error::InvalidData("missing digest".into()))?,
            );
            let options = options.get(id).cloned().unwrap_or_else(|| json!({}));
            if !options.is_object() || options.to_string().len() > 65536 {
                return Err(Error::InvalidData("invalid mod options".into()));
            }
            let format = row.get::<String>(0)?;
            let patch = polymer_patch::Format::get(&format);
            if patch.is_some_and(|f| !f.supports(platform)) {
                return Err(Error::InvalidData(format!(
                    "{format} does not support {platform}"
                )));
            }
            encoding.push(json!([format, digest.to_hex().as_str(), options]));
            steps.push(Step {
                id: *id,
                digest,
                options,
                pack: row.get::<i64>(3)? != 0,
                fixed_disc: patch.is_some_and(|f| f.fixed_disc()),
                lineage: Self::uuid(row.get_value(2)?)?,
            });
        }
        let hash = blake3::hash(json!(["polymer:chain:v1", encoding]).to_string().as_bytes());
        Ok(Chain { steps, hash })
    }

    pub async fn variant(&self, id: Uuid) -> Result<Option<VariantInfo>, Error> {
        let db = self.connection().await?;
        let mut rows=db.query("SELECT v.base_binary_id,v.base_launchable_id,lower(hex(v.chain_blake3)),lower(hex(r.save_key)),r.binary_id,v.filename,v.byte_length,s.mod_id,s.options,b.blake3
            FROM variants v JOIN binaries b ON b.id=v.binary_id JOIN variants r ON r.binary_id=coalesce(b.parent_binary_id,b.id)
            LEFT JOIN variant_steps s ON s.binary_id=v.binary_id WHERE v.binary_id=?1 ORDER BY s.ordinal",[Self::id(id)]).await?;
        let Some(row) = rows.next().await? else {
            return Ok(None);
        };
        let mut info = VariantInfo {
            binary_id: id,
            base_binary: Self::uuid(row.get_value(0)?)?,
            base: Self::optional_uuid(row.get_value(1)?)?,
            chain: row.get(2)?,
            save_key: row.get(3)?,
            root: Self::uuid(row.get_value(4)?)?,
            filename: row.get(5)?,
            byte_length: row.get::<i64>(6)? as u64,
            digest: Self::blob(row.get_value(9)?)?,
            steps: vec![],
            options: BTreeMap::new(),
        };
        let mut next = Some(row);
        while let Some(row) = next {
            if let Some(step) = Self::optional_uuid(row.get_value(7)?)? {
                info.steps.push(step);
                info.options.insert(
                    step,
                    serde_json::from_str(&row.get::<String>(8)?)
                        .map_err(|e| Error::InvalidData(e.to_string()))?,
                );
            }
            next = rows.next().await?;
        }
        Ok(Some(info))
    }

    pub async fn patch_overlay(
        &self,
        id: Uuid,
    ) -> Result<Option<(std::path::PathBuf, polymer_patch::PatchOverlay)>, Error> {
        let Some(info) = self.variant(id).await? else {
            return Ok(None);
        };
        let base = info.base_id(self).await?;
        let launch = self.launchable(base).await?;
        let chain = self
            .chain(&launch.identified.platform, &info.steps, &info.options)
            .await?;
        if launch.binary_id != info.base_binary || chain.hash.to_hex().as_str() != info.chain {
            return Err(Error::InvalidData("disc variant changed".into()));
        }
        if !chain.steps.iter().any(|step| !step.pack) {
            return Ok(None);
        }
        let (path, fixed) = chain.source_path(&launch)?;
        let (image, view) = Image::build(self, path.clone(), &chain, fixed).await?;
        if !fixed
            && (info.byte_length != image.size
                || info.digest.as_slice() != image.digest.as_bytes()
                || info.filename != image.name)
        {
            return Err(Error::InvalidData("variant image changed".into()));
        }
        Ok(Some((Image::mount_path(&path, &image.name), view)))
    }

    async fn prepare_disc(&self, disc: &VariantDisc) -> Result<PreparedDisc, Error> {
        let base = self.launchable(disc.base).await?;
        if matches!(base.identified.path, LaunchableUri::Variant(_)) {
            return Err(Error::InvalidData("variants cannot be nested".into()));
        }
        let chain = self
            .chain(&base.identified.platform, &disc.steps, &disc.options)
            .await?;
        let image = if chain.steps.iter().any(|s| !s.pack) {
            let (path, fixed) = chain.source_path(&base)?;
            let (image, _) = Image::build(self, path, &chain, fixed).await?;
            (!fixed).then_some(image)
        } else {
            None
        };
        Ok(PreparedDisc { base, chain, image })
    }

    pub async fn resolve_variant(&self, mut launch: Launchable) -> Result<Launchable, Error> {
        let LaunchableUri::Variant(id) = launch.identified.path else {
            return Ok(launch);
        };
        let _lease = self.mod_lease(false).await?;
        let info = self
            .variant(id)
            .await?
            .ok_or_else(|| Error::NotFound(id.to_string()))?;
        let base = info.base_id(self).await?;
        let base = self.launchable(base).await?;
        let chain = self
            .chain(&base.identified.platform, &info.steps, &info.options)
            .await?;
        if base.binary_id != info.base_binary || chain.hash.to_hex().as_str() != info.chain {
            return Err(Error::InvalidData(
                "variant or base image changed during preparation".into(),
            ));
        }
        if chain.steps.iter().any(|s| !s.pack) && base.identified.manifest.is_none() {
            let (path, _) = chain.source_path(&base)?;
            launch.identified.path = LaunchableUri::file(Image::mount_path(&path, &info.filename))?;
        } else {
            let parent = launch.identified.parent_binary_id;
            launch.identified = base.identified;
            launch.identified.parent_binary_id = parent;
        }
        Ok(launch)
    }

    pub async fn create_variant(&self, name: &str, discs: &[VariantDisc]) -> Result<Uuid, Error> {
        self.write_variant(None, name, discs, &Default::default())
            .await
    }

    pub async fn update_variant(
        &self,
        id: Uuid,
        name: &str,
        discs: &[VariantDisc],
    ) -> Result<Uuid, Error> {
        self.write_variant(Some(id), name, discs, &Default::default())
            .await
    }
}

impl VariantInfo {
    async fn base_id(&self, catalog: &GameCatalog) -> Result<Uuid, Error> {
        if let Some(id) = self.base {
            return Ok(id);
        }
        let mut rows = catalog
            .connection()
            .await?
            .query(
                "SELECT id FROM launchables WHERE binary_id=?1 ORDER BY id LIMIT 1",
                [GameCatalog::id(self.base_binary)],
            )
            .await?;
        GameCatalog::uuid(
            rows.next()
                .await?
                .ok_or_else(|| Error::NotFound("base ROM is unavailable".into()))?
                .get_value(0)?,
        )
    }
}

impl Chain {
    fn source_path(&self, launch: &Launchable) -> Result<(std::path::PathBuf, bool), Error> {
        if let Some(manifest) = &launch.identified.manifest {
            return manifest
                .data_track()
                .map(|file| (file.path.clone(), true))
                .map_err(Error::InvalidData);
        }
        let LaunchableUri::File(path) = &launch.identified.path else {
            return Err(Error::InvalidData(
                "byte patches require a physical ROM".into(),
            ));
        };
        let extension = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        let disc = matches!(extension.as_str(), "iso" | "img" | "gcm" | "mdf" | "nrg")
            || (extension == "bin"
                && matches!(
                    launch.identified.platform.as_str(),
                    "SONY_PSX" | "SONY_PS2" | "SEGA_SAT" | "SEGA_CD" | "SEGA_32X_CD"
                ));
        Ok((
            path.clone(),
            disc && self.steps.iter().all(|s| s.pack || s.fixed_disc),
        ))
    }
}
