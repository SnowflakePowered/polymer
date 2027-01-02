use super::{GameCatalog, GameCatalogError as Error, VariantDisc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use turso::{Value as Sql, transaction::TransactionBehavior};
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModBinding {
    pub mod_id: Uuid,
    pub enabled: bool,
    #[serde(default)]
    pub options: Value,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum ModCommand {
    List,
    Formats,
    Summary {
        game: Uuid,
    },
    Compatible {
        base: Uuid,
    },
    Variant {
        id: Uuid,
    },
    Create {
        name: String,
        discs: Vec<VariantDisc>,
        #[serde(default)]
        revisions: std::collections::BTreeMap<Uuid, Uuid>,
    },
    Update {
        id: Uuid,
        name: String,
        discs: Vec<VariantDisc>,
        #[serde(default)]
        revisions: std::collections::BTreeMap<Uuid, Uuid>,
    },
    Remove {
        id: Uuid,
    },
    Stack {
        game: Uuid,
    },
    SetStack {
        game: Uuid,
        bindings: Vec<ModBinding>,
    },
    Codes {
        game: Uuid,
    },
    Toggle {
        game: Uuid,
        format: String,
        source: String,
        id: String,
        enabled: bool,
        value: Option<Value>,
    },
}

impl GameCatalog {
    pub async fn mods(&self, command: ModCommand) -> Result<Value, Error> {
        use ModCommand::*;
        match command {
            Formats => {
                let formats = polymer_consolestorage::installable::ModDepots::all()
                    .map(|depot| {
                        let format = &depot.format;
                        json!({"id":format.id,"platforms":format.platforms,"provider":format.provider,
                            "class":"console","version":format.version,"label":format.id,
                            "stack":format.stack,"requiresVariant":format.requires_variant})
                    })
                    .chain(polymer_patch::Format::ALL.iter().map(|f| json!({
                        "id":f.id, "platforms":f.platforms, "provider":"host",
                        "class":"console", "version":1, "label":f.id
                    })));
                Ok(Value::Array(formats.collect()))
            }
            List => self.list_mods().await,
            Summary { game } => self.stack_summary(game).await,
            Compatible { base } => self.compatible_mods(base).await,
            Variant { id } => Ok(json!(self.variant(id).await?)),
            Create {
                name,
                discs,
                revisions,
            } => Ok(json!(
                self.write_variant(None, &name, &discs, &revisions)
                    .await?
                    .simple()
                    .to_string()
            )),
            Update {
                id,
                name,
                discs,
                revisions,
            } => Ok(json!(
                self.write_variant(Some(id), &name, &discs, &revisions)
                    .await?
                    .simple()
                    .to_string()
            )),
            Remove { id } => self.remove_mod(id).await,
            Stack { game } => self.mod_stack(game).await,
            SetStack { game, bindings } => self.set_mod_stack(game, &bindings).await,
            Codes { game } => self.codes(game).await,
            Toggle {
                game,
                format,
                source,
                id,
                enabled,
                value,
            } => {
                let mut params = vec![
                    Self::id(game),
                    Sql::from(format),
                    Sql::from(source),
                    Sql::from(id),
                ];
                let sql = if enabled {
                    params.push(Sql::from(value.unwrap_or_default().to_string()));
                    "INSERT INTO code_toggles VALUES(?1,?2,?3,?4,?5) ON CONFLICT(game,format,source,entry) DO UPDATE SET value=excluded.value"
                } else {
                    "DELETE FROM code_toggles WHERE game=?1 AND format=?2 AND source=?3 AND entry=?4"
                };
                self.connection().await?.execute(sql, params).await?;
                Ok(Value::Null)
            }
        }
    }

    async fn list_mods(&self) -> Result<Value, Error> {
        let mut rows=self.connection().await?.query("SELECT m.id,m.name,m.format,lower(hex(m.content_blake3)),m.lineage,p.source_size,p.source_crc32,k.title,k.platform,k.descriptor,k.settings,k.entrypoint FROM mods m LEFT JOIN patch_targets p ON m.id=p.mod_id LEFT JOIN mod_packs k ON k.mod_id=m.id ORDER BY m.name,m.id",()).await?;
        let mut result = vec![];
        while let Some(row) = rows.next().await? {
            let format = row.get::<String>(2)?;
            let stored: Option<super::ModFormat> = row
                .get::<Option<String>>(9)?
                .map(|s| serde_json::from_str(&s))
                .transpose()
                .map_err(|e| Error::InvalidData(e.to_string()))?;
            let descriptor = polymer_consolestorage::installable::ModDepots::get(&format)
                .map(|d| &d.format)
                .or(stored.as_ref());
            let platforms = descriptor
                .filter(|d| !d.platforms.is_empty())
                .map(|d| json!(d.platforms))
                .or_else(|| {
                    polymer_patch::Format::get(&format)
                        .filter(|f| !f.platforms.is_empty())
                        .map(|f| json!(f.platforms))
                });
            let definitions: Vec<polymer_consolestorage::installable::ModDefinition> =
                serde_json::from_str(
                    &row.get::<Option<String>>(10)?
                        .unwrap_or_else(|| "[]".into()),
                )
                .map_err(|e| Error::InvalidData(e.to_string()))?;
            let entrypoint = row.get::<Option<String>>(11)?;
            result.push(json!({
                "entrypoint":entrypoint,
                "settings":definitions.into_iter().flat_map(|d| d.settings).collect::<Vec<_>>(),
                "requiresVariant":entrypoint.is_some() || descriptor.is_some_and(|d| d.requires_variant),
                "title":row.get::<Option<String>>(7)?,
                "platform":row.get::<Option<String>>(8)?,
                "platforms":platforms,
                "stack":descriptor.map(|d| d.stack),
                "id":Self::uuid(row.get_value(0)?)?,
                "name":row.get::<String>(1)?,
                "format":format,
                "digest":row.get::<String>(3)?,
                "lineage":Self::uuid(row.get_value(4)?)?,
                "sourceSize":row.get::<Option<i64>>(5)?,
                "sourceCrc32":row.get::<Option<i64>>(6)?
            }));
        }
        Ok(Value::Array(result))
    }

    async fn remove_mod(&self, id: Uuid) -> Result<Value, Error> {
        let mut db = self.connection().await?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        let mut rows = tx
            .query(
                "SELECT binary_id FROM variant_steps WHERE mod_id=?1",
                [Self::id(id)],
            )
            .await?;
        let mut in_use = Vec::new();
        while let Some(row) = rows.next().await? {
            in_use.push(Self::uuid(row.get_value(0)?)?.to_string());
        }
        drop(rows);
        if !in_use.is_empty() {
            return Err(Error::InvalidData(format!(
                "mod required by variants {}",
                in_use.join(", ")
            )));
        }
        tx.execute(
            "DELETE FROM code_listings WHERE source=?1",
            [id.to_string()],
        )
        .await?;
        tx.execute("DELETE FROM mods WHERE id=?1", [Self::id(id)])
            .await?;
        tx.commit().await?;
        self.collect_mods().await?;
        Ok(Value::Null)
    }

    pub async fn mod_stack(&self, game: Uuid) -> Result<Value, Error> {
        let mut rows=self.connection().await?.query("SELECT m.id,m.format,m.name,lower(hex(m.content_blake3)),b.enabled,b.options FROM mod_bindings b JOIN mods m ON m.id=b.mod_id WHERE b.game=?1 ORDER BY b.position",[Self::id(game)]).await?;
        let mut result = vec![];
        while let Some(row) = rows.next().await? {
            let options: Value = serde_json::from_str(&row.get::<String>(5)?)
                .map_err(|e| Error::InvalidData(e.to_string()))?;
            result.push(json!({"modId":Self::uuid(row.get_value(0)?)?,"format":row.get::<String>(1)?,"name":row.get::<String>(2)?,"digest":row.get::<String>(3)?,"enabled":row.get::<i64>(4)?!=0,"options":options}));
        }
        Ok(Value::Array(result))
    }

    async fn set_mod_stack(&self, game: Uuid, bindings: &[ModBinding]) -> Result<Value, Error> {
        let mut db = self.connection().await?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        self.require_root(&tx, game).await?;
        tx.execute("DELETE FROM mod_bindings WHERE game=?1", [Self::id(game)])
            .await?;
        for (n, b) in bindings.iter().enumerate() {
            let count=tx.execute("INSERT INTO mod_bindings SELECT ?1,id,?3,?4,?5 FROM mods WHERE id=?2 AND NOT EXISTS(SELECT 1 FROM patch_targets WHERE mod_id=?2)",
                vec![Self::id(game),Self::id(b.mod_id),Sql::from(n as i64),Sql::from(i64::from(b.enabled)),Sql::from(b.options.to_string())]).await?;
            if count != 1 {
                return Err(Error::InvalidData(
                    "unknown pack or byte patch used as optional binding".into(),
                ));
            }
        }
        Self::validate_mods(&tx, game).await?;
        let mut rows = tx
            .query(
                "SELECT DISTINCT source FROM code_listings WHERE game=?1",
                [Self::id(game)],
            )
            .await?;
        let mut removed = vec![];
        while let Some(row) = rows.next().await? {
            let source = row.get::<String>(0)?;
            if let Ok(id) = Uuid::parse_str(&source)
                && !bindings.iter().any(|b| b.mod_id == id)
            {
                removed.push(source)
            }
        }
        drop(rows);
        for source in removed {
            tx.execute(
                "DELETE FROM code_listings WHERE game=?1 AND source=?2",
                vec![Self::id(game), Sql::from(source)],
            )
            .await?;
        }
        tx.commit().await?;
        self.mod_stack(game).await
    }

    pub async fn record_codes(
        &self,
        game: Uuid,
        format: &str,
        source: &str,
        entries: &[Value],
    ) -> Result<(), Error> {
        let mut db = self.connection().await?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        let params = vec![
            Self::id(game),
            Sql::from(format.to_owned()),
            Sql::from(source.to_owned()),
        ];
        let mut rows = tx
            .query(
                "SELECT entry FROM code_listings WHERE game=?1 AND format=?2 AND source=?3",
                params.clone(),
            )
            .await?;
        let mut stale = std::collections::HashSet::new();
        while let Some(row) = rows.next().await? {
            stale.insert(row.get::<String>(0)?);
        }
        drop(rows);
        let mut seen = std::collections::HashSet::new();
        for item in entries {
            let id = item["id"]
                .as_str()
                .filter(|id| !id.is_empty() && seen.insert(*id))
                .ok_or_else(|| Error::InvalidData("invalid or duplicate code id".into()))?;
            stale.remove(id);
            let mut values = params.clone();
            values.extend([Sql::from(id.to_owned()), Sql::from(item.to_string())]);
            tx.execute("INSERT INTO code_listings VALUES(?1,?2,?3,?4,?5) ON CONFLICT(game,format,source,entry) DO UPDATE SET data=excluded.data",values).await?;
        }
        for id in stale {
            let mut values = params.clone();
            values.push(Sql::from(id));
            tx.execute(
                "DELETE FROM code_listings WHERE game=?1 AND format=?2 AND source=?3 AND entry=?4",
                values,
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn codes(&self, game: Uuid) -> Result<Value, Error> {
        let mut rows=self.connection().await?.query("SELECT l.format,l.source,l.data,t.value FROM code_listings l LEFT JOIN code_toggles t USING(game,format,source,entry) WHERE l.game=?1 ORDER BY l.format,l.source,l.entry",[Self::id(game)]).await?;
        let disabled = self
            .mod_stack(game)
            .await?
            .as_array()
            .into_iter()
            .flatten()
            .filter(|b| b["enabled"] == false)
            .map(|b| b["modId"].clone())
            .collect::<Vec<_>>();
        let mut result = Vec::new();
        while let Some(row) = rows.next().await? {
            if disabled
                .iter()
                .any(|id| id.as_str() == row.get::<String>(1).ok().as_deref())
            {
                continue;
            }
            let mut code: Value = serde_json::from_str(&row.get::<String>(2)?)
                .map_err(|e| Error::InvalidData(e.to_string()))?;
            code["format"] = row.get::<String>(0)?.into();
            code["sourceId"] = row.get::<String>(1)?.into();
            let value = row.get::<Option<String>>(3)?;
            code["enabled"] = value.is_some().into();
            code["value"] = value
                .map(|v| serde_json::from_str(&v))
                .transpose()
                .map_err(|e| Error::InvalidData(e.to_string()))?
                .unwrap_or_default();
            result.push(code);
        }
        Ok(Value::Array(result))
    }
}
