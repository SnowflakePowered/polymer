use super::*;
use object_store::ObjectStoreExt;
use polymer_consolestorage::installable::{ModDefinition, ModDepot, ModOverride};

pub enum PackRoot {
    Directory(std::sync::Arc<tempfile::TempDir>),
    File(std::path::PathBuf),
}

impl PackRoot {
    pub fn path(&self) -> &Path {
        match self {
            Self::Directory(root) => root.path(),
            Self::File(path) => path,
        }
    }
}

pub struct PackView {
    pub entrypoint: Option<String>,
    pub format: String,
    pub title: String,
    pub root: PackRoot,
    pub overrides: usize,
    pub revision: String,
    pub required: bool,
    pub options: Json,
    pub source: Option<Uuid>,
    pub hidden: std::collections::BTreeSet<String>,
}

#[derive(Default)]
struct Stack {
    entrypoint: Option<String>,
    options: Json,
    source: Option<Uuid>,
    files: Manifest,
    external: Option<Uuid>,
    hidden: std::collections::BTreeSet<String>,
    overrides: usize,
    required: bool,
    requires_variant: bool,
    revision: Vec<Json>,
    keys: BTreeMap<String, Vec<String>>,
}

impl Stack {
    fn select_definitions(
        layout: &str,
        title: &str,
        metadata: &str,
        mut manifest: Option<&mut Manifest>,
    ) -> Result<bool, Error> {
        let definitions: Vec<ModDefinition> =
            serde_json::from_str(metadata).map_err(|e| Error::InvalidData(e.to_string()))?;
        if definitions.is_empty() {
            return Ok(true);
        }
        let depot = ModDepots::get(layout)
            .ok_or_else(|| Error::InvalidData("unknown definition format".into()))?;
        let mut compatible = false;
        for definition in definitions {
            if depot.handler.matches(title, definition.target) {
                compatible = true;
            } else if let Some(files) = manifest.as_deref_mut() {
                files.remove(&definition.path);
            }
        }
        Ok(compatible)
    }

    fn merge(&mut self, files: Manifest, pattern: Option<&regex::Regex>, depot: Option<&ModDepot>) {
        if let Some(pattern) = pattern {
            let mut groups = BTreeMap::<String, Vec<String>>::new();
            for name in files.keys() {
                if let Some(key) = pattern.captures(name).and_then(|c| c.get(1)) {
                    groups
                        .entry(key.as_str().to_ascii_lowercase())
                        .or_default()
                        .push(name.clone());
                }
            }
            for (key, names) in groups {
                if let Some(previous) = self.keys.insert(key, names) {
                    for name in previous {
                        self.overrides += usize::from(self.files.remove(&name).is_some())
                    }
                }
            }
        }
        for (name, digest) in files {
            match depot.and_then(|d| d.handler.overrides(&name)) {
                Some(ModOverride::Replace(other)) => {
                    self.overrides += usize::from(self.files.remove(&other).is_some())
                }
                Some(ModOverride::Hide(path)) => {
                    self.overrides += usize::from(self.files.remove(&path).is_some());
                    self.hidden.insert(path);
                    continue;
                }
                None => {}
            }
            self.hidden.remove(&name);
            self.overrides += usize::from(self.files.insert(name, digest).is_some());
        }
    }

    async fn snapshot(
        self,
        catalog: &GameCatalog,
        format: String,
        title: String,
    ) -> Result<PackView, Error> {
        let revision = blake3::hash(json!([format, title, self.revision]).to_string().as_bytes())
            .to_hex()
            .to_string();
        let root = if let Some(id) = self.external {
            PackRoot::File(catalog.mod_file(id).await?)
        } else {
            let root = tempfile::tempdir()?;
            for (name, hash) in self.files {
                if name.contains([':', '\\'])
                    || name.split('/').any(|p| matches!(p, "" | "." | ".."))
                {
                    return Err(Error::InvalidData("invalid sealed path".into()));
                }
                let data = catalog
                    .objects
                    .get(&GameCatalog::pack_key(&hash))
                    .await?
                    .bytes()
                    .await?;
                if blake3::hash(&data).to_hex().as_str() != hash {
                    return Err(Error::InvalidData(format!(
                        "pack digest mismatch for {name}"
                    )));
                }
                let file = root.path().join(name);
                tokio::fs::create_dir_all(file.parent().unwrap()).await?;
                tokio::fs::write(file, data).await?;
            }
            PackRoot::Directory(std::sync::Arc::new(root))
        };
        Ok(PackView {
            entrypoint: self.entrypoint,
            source: self.source,
            options: self.options,
            hidden: self.hidden,
            format,
            title,
            root,
            overrides: self.overrides,
            revision,
            required: self.required,
        })
    }
}

impl GameCatalog {
    async fn mod_file(&self, id: Uuid) -> Result<std::path::PathBuf, Error> {
        use polymer_consolestorage::installable::{FileDepot, ModFile};
        let mut rows = self
            .connection()
            .await?
            .query(
                "SELECT path,digest FROM mod_files WHERE mod_id=?1 ORDER BY path",
                [Self::id(id)],
            )
            .await?;
        while let Some(row) = rows.next().await? {
            let path = std::path::PathBuf::from(row.get::<String>(0)?);
            if let Ok(file) = ModFile::load(&path, ()).await
                && file.digest.to_hex().as_str() == row.get::<String>(1)?
            {
                return Ok(path);
            }
        }
        Err(Error::InvalidData(format!(
            "mod file {id} is missing or changed"
        )))
    }

    pub(in crate::games::catalog) async fn validate_mods(
        db: &turso::Connection,
        game: Uuid,
    ) -> Result<(), Error> {
        let stacks = Self::resolve_stacks(db, game, false).await?;
        if stacks.iter().any(|((format, _, _), stack)| {
            stack.requires_variant
                && !stack.required
                && !stacks
                    .iter()
                    .any(|((other, _, _), entry)| other == format && entry.required)
        }) {
            return Err(Error::InvalidData(
                "this pack requires a separate variant".into(),
            ));
        }
        if Self::resolve_stacks(db, game, true)
            .await?
            .values()
            .any(|stack| stack.required)
        {
            return Err(Error::InvalidData(
                "bind codes through the optional pack list".into(),
            ));
        }
        Ok(())
    }

    pub(in crate::games::catalog) async fn stack_summary(&self, game: Uuid) -> Result<Json, Error> {
        Ok(Json::Array(self.stacks(game,false).await?.into_iter().map(|((format,title,_),stack)|json!({"format":format,"title":title,"overrides":stack.overrides,"files":stack.files.len()})).collect()))
    }

    pub async fn pack_formats(&self, game: Uuid) -> Result<Vec<String>, Error> {
        Ok(self
            .stacks(game, false)
            .await?
            .into_iter()
            .filter_map(|((layout, _, _), stack)| stack.required.then_some(layout))
            .collect())
    }

    pub async fn pack_views(&self, game: Uuid) -> Result<Vec<PackView>, Error> {
        self.content_views(game, false).await
    }

    pub async fn content_views(&self, game: Uuid, codes: bool) -> Result<Vec<PackView>, Error> {
        let _lease = self.mod_lease(false).await?;
        let stacks = self.stacks(game, codes).await?;
        let mut result = vec![];
        for ((format, title, _), stack) in stacks {
            result.push(stack.snapshot(self, format, title).await?)
        }
        Ok(result)
    }

    async fn stacks(
        &self,
        game: Uuid,
        codes: bool,
    ) -> Result<BTreeMap<(String, String, usize), Stack>, Error> {
        let db = self.connection().await?;
        Self::resolve_stacks(&db, game, codes).await
    }

    fn pack_target<'a>(
        format: &'a str,
        descriptor: Option<&ModFormat>,
        platform: &str,
        target: Option<String>,
        title_id: Option<String>,
        serial: Option<String>,
        internal: Option<String>,
    ) -> Option<(&'a str, String)> {
        if let Some(desc) = descriptor {
            let matches = |id: &str| {
                desc.matches(platform, id, serial.as_deref(), title_id.as_deref())
                    || desc.matches(platform, id, internal.as_deref(), None)
            };
            let id = target.as_deref().unwrap_or_default();
            let selected = if desc.targets.is_some() {
                id.split(',').find(|t| matches(t))?
            } else if matches(id) {
                id
            } else {
                return None;
            };
            let title = if selected.is_empty() {
                serial.or(title_id).unwrap_or_default()
            } else {
                selected.to_owned()
            };
            return Some((format, title));
        }
        let (layout, title) = ModDepots::target(format, platform, title_id, serial)?;
        if target.is_some_and(|id| !id.eq_ignore_ascii_case(&title)) {
            return None;
        }
        Some((layout, title))
    }

    pub(in crate::games::catalog) async fn compatible_mods(
        &self,
        base: Uuid,
    ) -> Result<Json, Error> {
        let launch = self.launchable(base).await?;
        let info = &launch.identified;
        let mut rows=self.connection().await?.query("SELECT m.id,m.format,p.descriptor,p.title,(SELECT string_value FROM metadata WHERE key='package.internalname' AND parent_binary_id=?1 LIMIT 1),p.settings FROM mods m JOIN mod_packs p ON m.id=p.mod_id",[Self::id(launch.binary_id)]).await?;
        let mut result = vec![];
        while let Some(row) = rows.next().await? {
            let desc: Option<ModFormat> = row
                .get::<Option<String>>(2)?
                .map(|s| serde_json::from_str(&s))
                .transpose()
                .map_err(|e| Error::InvalidData(e.to_string()))?;
            let format = row.get::<String>(1)?;
            if let Some((layout, title)) = Self::pack_target(
                &format,
                desc.as_ref(),
                &info.platform,
                row.get(3)?,
                info.title_id.clone(),
                info.serial.clone(),
                row.get(4)?,
            ) && Stack::select_definitions(layout, &title, &row.get::<String>(5)?, None)?
            {
                result.push(Self::uuid(row.get_value(0)?)?);
            }
        }
        drop(rows);
        let mut rows = self
            .connection()
            .await?
            .query(
                "SELECT DISTINCT source_size FROM patch_targets WHERE source_size IS NOT NULL",
                (),
            )
            .await?;
        let mut sizes = Vec::new();
        while let Some(row) = rows.next().await? {
            sizes.push(row.get::<i64>(0)? as u64)
        }
        drop(rows);
        if !sizes.is_empty()
            && let Ok(path) = info.path.binary_path()
            && path.is_file()
        {
            let source = tokio::task::spawn_blocking(move || Self::patch_identity(&path, &sizes))
                .await
                .map_err(|e| Error::InvalidData(e.to_string()))?;
            if let Ok(Some(source)) = source {
                result.extend(
                    self.matching_patches(source)
                        .await?
                        .into_iter()
                        .filter(|p| {
                            polymer_patch::Format::get(&p.format)
                                .is_some_and(|f| f.supports(&info.platform))
                        })
                        .map(|p| p.id),
                )
            }
        }
        Ok(json!(result))
    }

    async fn resolve_stacks(
        db: &turso::Connection,
        game: Uuid,
        codes: bool,
    ) -> Result<BTreeMap<(String, String, usize), Stack>, Error> {
        let mut rows=db.query("SELECT b.platform,b.title_id,m.format,p.title,p.manifest,step.required,step.options,lower(hex(m.content_blake3)),p.descriptor,b.serial,m.id,
            (SELECT string_value FROM metadata WHERE key='package.internalname' AND parent_binary_id=coalesce((SELECT base_binary_id FROM variants WHERE binary_id=b.id),b.id) LIMIT 1),p.settings,p.entrypoint
            FROM binaries b JOIN (
              SELECT mod_id,ordinal AS position,options,1 AS required FROM variant_steps WHERE binary_id=?1
              UNION ALL SELECT mod_id,position,options,0 FROM mod_bindings WHERE game=?1 AND enabled=1
            ) step ON 1=1 JOIN mods m ON m.id=step.mod_id JOIN mod_packs p ON p.mod_id=m.id
            WHERE b.id=?1 ORDER BY step.required DESC,step.position",[Self::id(game)]).await?;
        let mut stacks = BTreeMap::<(String, String, usize), Stack>::new();
        let mut groups = BTreeMap::new();
        let mut has_entrypoint = false;
        while let Some(row) = rows.next().await? {
            let platform = row.get::<String>(0)?;
            let descriptor: Option<ModFormat> = row
                .get::<Option<String>>(8)?
                .map(|v| serde_json::from_str(&v))
                .transpose()
                .map_err(|e| Error::InvalidData(e.to_string()))?;
            if descriptor
                .as_ref()
                .is_some_and(|d| d.stack == ModStack::Codes)
                != codes
            {
                continue;
            }
            let target = row.get::<Option<String>>(3)?;
            let title_id = row.get::<Option<String>>(1)?;
            let serial = row.get::<Option<String>>(9)?;
            let format = row.get::<String>(2)?;
            let (layout, title) = Self::pack_target(
                &format,
                descriptor.as_ref(),
                &platform,
                target,
                title_id,
                serial,
                row.get(11)?,
            )
            .ok_or_else(|| Error::InvalidData("pack belongs to a different game".into()))?;
            let mut files = serde_json::from_str(&row.get::<String>(4)?)
                .map_err(|e| Error::InvalidData(e.to_string()))?;
            if !Stack::select_definitions(
                layout,
                &title,
                &row.get::<String>(12)?,
                Some(&mut files),
            )? {
                return Err(Error::InvalidData("no compatible mod definition".into()));
            }
            let console = ModDepots::get(layout);
            let descriptor = console.map(|d| &d.format).or(descriptor.as_ref());
            let native = codes || descriptor.is_some_and(|d| d.stack == ModStack::Native);
            let position = if native { stacks.len() + 1 } else { 0 };
            let stack = stacks.entry((layout.into(), title, position)).or_default();
            let required = row.get::<i64>(5)? != 0;
            let entrypoint = row.get::<Option<String>>(13)?;
            if let Some(path) = entrypoint.as_ref() {
                if !required || has_entrypoint {
                    return Err(Error::InvalidData(
                        "a launcher must be the sole entrypoint of a variant".into(),
                    ));
                }
                has_entrypoint = true;
                stack.entrypoint = Some(path.clone());
            }
            if let Some(desc) = descriptor {
                stack.requires_variant = desc.requires_variant;
                let group =
                    console.map_or(desc.group.as_deref(), |d| d.group(entrypoint.is_some()));
                if let Some(group) = group
                    && groups
                        .insert(group.to_owned(), layout.to_owned())
                        .is_some_and(|other| other != layout || desc.stack == ModStack::None)
                {
                    return Err(Error::InvalidData(format!(
                        "conflicting formats in {group}"
                    )));
                }
                if desc.storage == ModStorage::File {
                    stack.external = Some(Self::uuid(row.get_value(10)?)?);
                }
            }
            if codes {
                stack.source = Some(Self::uuid(row.get_value(10)?)?);
            }
            stack.options = serde_json::from_str(&row.get::<String>(6)?)
                .map_err(|e| Error::InvalidData(e.to_string()))?;
            if !stack.revision.is_empty() && descriptor.is_some_and(|d| d.stack == ModStack::None) {
                return Err(Error::InvalidData(format!(
                    "{layout} only supports one pack"
                )));
            }
            let key = descriptor
                .and_then(|d| d.key.as_deref())
                .map(regex::Regex::new)
                .transpose()
                .map_err(|e| Error::InvalidData(e.to_string()))?;
            stack.required |= required;
            stack
                .revision
                .push(json!([row.get::<String>(7)?, row.get::<String>(6)?]));
            stack.merge(files, key.as_ref(), console);
        }
        Ok(stacks)
    }
}
