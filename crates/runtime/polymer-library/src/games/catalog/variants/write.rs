use super::{Error, GameCatalog, LaunchableUri, PreparedDisc, VariantDisc};
use serde_json::json;
use turso::{
    Value,
    transaction::{Transaction, TransactionBehavior},
};
use uuid::Uuid;

impl PreparedDisc {
    fn save_key(discs: &[Self]) -> Vec<u8> {
        let base = &discs[0].base.identified;
        let identity = if let Some(title) = &base.title_id {
            json!(["titleId", title])
        } else if let Some(serial) = &base.serial {
            json!(["serial", serial])
        } else {
            json!([
                "binaryDigest",
                blake3::Hash::from_bytes(base.binary_blake3)
                    .to_hex()
                    .as_str()
            ])
        };
        let lineages = discs
            .iter()
            .map(|disc| {
                disc.chain
                    .steps
                    .iter()
                    .map(|s| s.lineage)
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        blake3::hash(
            json!(["polymer:variant-save:v1", base.platform, identity, lineages])
                .to_string()
                .as_bytes(),
        )
        .as_bytes()
        .to_vec()
    }

    async fn store(
        &self,
        tx: &Transaction<'_>,
        id: Uuid,
        parent: Option<Uuid>,
        update: bool,
        key: Value,
    ) -> Result<(), Error> {
        let binary = GameCatalog::id(id);
        let base = GameCatalog::id(self.base.binary_id);
        let source = GameCatalog::id(self.base.id);
        let mut rows = tx
            .query(
                "SELECT id FROM launchables WHERE id=?1 AND binary_id=?2 AND path=?3",
                vec![
                    source.clone(),
                    base.clone(),
                    Value::from(self.base.identified.path.url()?.to_string()),
                ],
            )
            .await?;
        if rows.next().await?.is_none() {
            return Err(Error::InvalidData("base changed during preparation".into()));
        }
        drop(rows);
        let digest = Value::from(
            self.image
                .as_ref()
                .map_or(self.base.identified.binary_blake3, |i| *i.digest.as_bytes())
                .to_vec(),
        );
        let chain = Value::from(self.chain.hash.as_bytes().to_vec());
        let filename = Value::from(
            self.image
                .as_ref()
                .map_or_else(|| self.base.identified.path.to_string(), |i| i.name.clone()),
        );
        let size = Value::from(self.image.as_ref().map_or(0, |i| i.size as i64));
        if update {
            tx.execute(
                "UPDATE binaries SET blake3=?2 WHERE id=?1",
                vec![binary.clone(), digest],
            )
            .await?;
            tx.execute("UPDATE variants SET base_launchable_id=?2,chain_blake3=?3,filename=?4,byte_length=?5 WHERE binary_id=?1",vec![binary.clone(),source,chain,filename,size]).await?;
            tx.execute(
                "DELETE FROM variant_steps WHERE binary_id=?1",
                [binary.clone()],
            )
            .await?;
        } else {
            tx.execute("INSERT INTO binaries(id,blake3,platform,serial,title_id,disc_number,requires_license,parent_binary_id)
                SELECT ?1,?2,platform,serial,title_id,disc_number,requires_license,?3 FROM binaries WHERE id=?4",vec![binary.clone(),digest,parent.map_or(Value::Null,GameCatalog::id),base.clone()]).await?;
            tx.execute("INSERT INTO variants(binary_id,base_binary_id,base_launchable_id,chain_blake3,save_key,filename,byte_length) VALUES (?1,?2,?3,?4,?5,?6,?7)",vec![binary.clone(),base,source,chain,key,filename,size]).await?;
            tx.execute(
                "INSERT INTO launchables(id,binary_id,path,manual) VALUES(?1,?2,?3,1)",
                vec![
                    GameCatalog::id(Uuid::now_v7()),
                    binary.clone(),
                    Value::from(LaunchableUri::Variant(id).to_string()),
                ],
            )
            .await?;
        }
        for (n, step) in self.chain.steps.iter().enumerate() {
            tx.execute(
                "INSERT INTO variant_steps(binary_id,ordinal,mod_id,options) VALUES(?1,?2,?3,?4)",
                vec![
                    binary.clone(),
                    Value::from(n as i64),
                    GameCatalog::id(step.id),
                    Value::from(step.options.to_string()),
                ],
            )
            .await?;
        }
        Ok(())
    }
}

impl GameCatalog {
    async fn apply_revisions(
        tx: &Transaction<'_>,
        discs: &mut [PreparedDisc],
        revisions: &std::collections::BTreeMap<Uuid, Uuid>,
    ) -> Result<(), Error> {
        for (&id, &previous) in revisions {
            if revisions.contains_key(&previous)
                || !discs
                    .iter()
                    .any(|d| d.chain.steps.iter().any(|s| s.id == id))
            {
                return Err(Error::InvalidData("invalid revision selection".into()));
            }
            let n=tx.execute("UPDATE mods SET lineage=(SELECT lineage FROM mods WHERE id=?2) WHERE id=?1 AND format=(SELECT format FROM mods WHERE id=?2) AND NOT EXISTS(SELECT 1 FROM variant_steps WHERE mod_id=?1)",vec![Self::id(id),Self::id(previous)]).await?;
            if n != 1 {
                return Err(Error::InvalidData(
                    "revision must have the same format and be unused by variants".into(),
                ));
            }
        }
        for step in discs.iter_mut().flat_map(|d| &mut d.chain.steps) {
            let mut rows = tx
                .query("SELECT lineage FROM mods WHERE id=?1", [Self::id(step.id)])
                .await?;
            step.lineage = Self::uuid(
                rows.next()
                    .await?
                    .ok_or_else(|| Error::InvalidData("mod removed during preparation".into()))?
                    .get_value(0)?,
            )?;
        }
        Ok(())
    }

    pub(in crate::games::catalog) async fn write_variant(
        &self,
        existing: Option<Uuid>,
        name: &str,
        discs: &[VariantDisc],
        revisions: &std::collections::BTreeMap<Uuid, Uuid>,
    ) -> Result<Uuid, Error> {
        if name.trim().is_empty()
            || discs.is_empty()
            || discs[0].steps.is_empty()
            || discs.len() > 255
            || discs.iter().any(|d| d.steps.len() > 64)
        {
            return Err(Error::InvalidData(
                "invalid variant name, disc set or patch chain".into(),
            ));
        }
        let _lease = self.mod_lease(false).await?;
        let mut prepared = Vec::new();
        for disc in discs {
            prepared.push(self.prepare_disc(disc).await?);
        }
        let root = existing.unwrap_or_else(Uuid::now_v7);
        let base = prepared[0].base.binary_id;
        let mut db = self.connection().await?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        Self::apply_revisions(&tx, &mut prepared, revisions).await?;
        let mut seen = std::collections::HashSet::new();
        for (i, disc) in prepared.iter().enumerate() {
            let parent = (i > 0).then_some(root);
            if !seen.insert(disc.base.binary_id)
                || disc.base.identified.parent_binary_id != parent.map(|_| base)
            {
                return Err(Error::InvalidData(
                    "expected a root followed by distinct discs from the same game".into(),
                ));
            }
            let id = if existing.is_some() {
                let mut rows=tx.query("SELECT v.binary_id FROM variants v JOIN binaries b ON b.id=v.binary_id WHERE coalesce(b.parent_binary_id,b.id)=?1 AND v.base_binary_id=?2",vec![Self::id(root),Self::id(disc.base.binary_id)]).await?;
                Self::uuid(
                    rows.next()
                        .await?
                        .ok_or_else(|| {
                            Error::InvalidData("cannot replace the base of a variant".into())
                        })?
                        .get_value(0)?,
                )?
            } else if i == 0 {
                root
            } else {
                Uuid::now_v7()
            };
            if i > 0 && disc.chain.steps.iter().any(|s| s.pack) {
                return Err(Error::InvalidData(
                    "put game-wide packs on the first disc".into(),
                ));
            }
            let key = if parent.is_none() {
                Value::from(PreparedDisc::save_key(&prepared))
            } else {
                Value::Null
            };
            disc.store(&tx, id, parent, existing.is_some(), key).await?;
            Self::validate_mods(&tx, id).await?;
        }
        let mut rows = tx
            .query(
                "SELECT count(*) FROM binaries WHERE id=?1 OR parent_binary_id=?1",
                [Self::id(base)],
            )
            .await?;
        if rows.next().await?.unwrap().get::<i64>(0)? != discs.len() as i64 {
            return Err(Error::InvalidData(
                "variant requires every base disc".into(),
            ));
        }
        drop(rows);
        tx.execute("DELETE FROM metadata WHERE parent_binary_id=?1 AND producer='polymer.variant' AND key='meta.title'",[Self::id(root)]).await?;
        tx.execute("INSERT INTO metadata(id,parent_binary_id,key,source,producer,ordinal,data_kind,string_value) VALUES(?1,?2,'meta.title','!variant','polymer.variant',0,'string',?3)",vec![Self::id(Uuid::now_v7()),Self::id(root),Value::from(name.trim().to_owned())]).await?;
        tx.commit().await?;
        Ok(root)
    }

    pub(in crate::games::catalog) async fn reassign_content(
        tx: &Transaction<'_>,
        old: Uuid,
        new: Uuid,
        launch: Uuid,
    ) -> Result<(), Error> {
        let mut rows = tx
            .query(
                "SELECT 1 FROM launchables WHERE binary_id=?1 LIMIT 1",
                [Self::id(old)],
            )
            .await?;
        let survives = rows.next().await?.is_some();
        drop(rows);
        if survives {
            tx.execute("UPDATE variants SET base_launchable_id=NULL WHERE base_binary_id=?1 AND base_launchable_id=?2",vec![Self::id(old),Self::id(launch)]).await?;
            return Ok(());
        }
        let args = vec![Self::id(old), Self::id(new)];
        let mut rows=tx.query("SELECT hex(a.binary_id),hex(b.binary_id) FROM variants a JOIN variants b ON a.chain_blake3=b.chain_blake3 WHERE a.save_key IS NOT NULL AND b.save_key IS NOT NULL AND a.base_binary_id=?1 AND b.base_binary_id=?2 LIMIT 1",args.clone()).await?;
        if let Some(row) = rows.next().await? {
            return Err(Error::InvalidData(format!(
                "variant collision between {} and {}",
                row.get::<String>(0)?,
                row.get::<String>(1)?
            )));
        }
        drop(rows);
        tx.execute(
            "UPDATE variants SET base_binary_id=?2 WHERE base_binary_id=?1",
            args.clone(),
        )
        .await?;
        tx.execute("UPDATE binaries SET (platform,serial,title_id,disc_number,requires_license)=(SELECT platform,serial,title_id,disc_number,requires_license FROM binaries WHERE id=?1) WHERE id IN (SELECT binary_id FROM variants WHERE base_binary_id=?1)",[Self::id(new)]).await?;
        tx.execute("INSERT OR IGNORE INTO mod_bindings SELECT ?2,mod_id,position+1+(SELECT coalesce(max(position),-1) FROM mod_bindings WHERE game=?2),enabled,options FROM mod_bindings WHERE game=?1 AND EXISTS(SELECT 1 FROM binaries WHERE id=?2 AND parent_binary_id IS NULL)",args.clone()).await?;
        tx.execute("INSERT OR IGNORE INTO code_listings SELECT ?2,format,source,entry,data FROM code_listings WHERE game=?1 AND EXISTS(SELECT 1 FROM binaries WHERE id=?2 AND parent_binary_id IS NULL)",args.clone()).await?;
        tx.execute("INSERT OR IGNORE INTO code_toggles SELECT ?2,format,source,entry,value FROM code_toggles WHERE game=?1 AND EXISTS(SELECT 1 FROM binaries WHERE id=?2 AND parent_binary_id IS NULL)",args).await?;
        Ok(())
    }

    pub(in crate::games::catalog) async fn delete_variants(
        tx: &Transaction<'_>,
        base: Uuid,
    ) -> Result<Vec<[u8; 32]>, Error> {
        let mut rows=tx.query("SELECT DISTINCT coalesce(b.parent_binary_id,b.id) FROM variants v JOIN binaries b ON v.binary_id=b.id JOIN binaries a ON v.base_binary_id=a.id WHERE a.id=?1 OR a.parent_binary_id=?1",[Self::id(base)]).await?;
        let mut ids = Vec::new();
        while let Some(row) = rows.next().await? {
            ids.push(Self::uuid(row.get_value(0)?)?)
        }
        drop(rows);
        let mut objects = Vec::new();
        for id in ids {
            objects.extend(Self::referenced_objects(tx, id, None).await?);
            tx.execute(
                "DELETE FROM binaries WHERE parent_binary_id=?1",
                [Self::id(id)],
            )
            .await?;
            tx.execute("DELETE FROM binaries WHERE id=?1", [Self::id(id)])
                .await?;
        }
        Ok(objects)
    }
}
