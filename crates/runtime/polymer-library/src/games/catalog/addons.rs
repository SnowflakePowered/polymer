use super::{GameCatalog, GameCatalogError, ImportOrigin, LibrarySource};
use polymer_consolestorage::installable::DepotType;
use std::path::{Path, PathBuf};
use turso::Value;

pub use polymer_consolestorage::installable::PackageAddon;

#[derive(Clone, Debug)]
pub struct AddonSource {
    pub addon: PackageAddon,
    pub host: PathBuf,
    pub stamp: String,
    pub digest: String,
}
impl GameCatalog {
    pub async fn replace_package_addons(
        &self,
        host: &Path,
        platform: &str,
        stamp: &str,
        package: &polymer_consolestorage::installable::FileTitle,
        origin: ImportOrigin,
    ) -> Result<(), GameCatalogError> {
        let key = LibrarySource::key(host);
        let mut connection = self.connection().await?;
        let tx = connection
            .transaction_with_behavior(turso::transaction::TransactionBehavior::Immediate)
            .await?;
        if origin == ImportOrigin::Source && !Self::covered(&tx, Some(&key)).await? {
            return Err(GameCatalogError::Uncovered(host.display().to_string()));
        }
        let mut existing = tx
            .query(
                "SELECT manual FROM package_addons WHERE host_key=?1 LIMIT 1",
                [key.clone()],
            )
            .await?;
        let manual = origin == ImportOrigin::Manual
            || existing
                .next()
                .await?
                .is_some_and(|r| r.get::<i64>(0).ok() == Some(1));
        drop(existing);
        tx.execute(
            "DELETE FROM package_addons WHERE host_key=?1",
            [key.clone()],
        )
        .await?;
        let objects = if package.application.is_none() {
            let roots = Self::delete_launchables(
                &tx,
                "manual = 0 AND host_key = ?1",
                vec![Value::from(key.clone())],
            )
            .await?;
            Self::prune_roots(&tx, &roots).await?
        } else {
            Vec::new()
        };
        for addon in &package.addons {
            let kind = match addon.kind {
                DepotType::AppUpdate => "appupdate",
                DepotType::AppContent => "appcontent",
                _ => {
                    return Err(GameCatalogError::InvalidData(
                        "expected update or DLC".into(),
                    ));
                }
            };
            tx.execute(
                "INSERT INTO package_addons
                 (host_key, host, host_stamp, platform, title, addon_id, member, kind, version, digest, manual)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                vec![
                    Value::from(key.clone()),
                    Value::from(host.to_string_lossy().into_owned()),
                    Value::from(stamp.to_owned()),
                    Value::from(platform.to_owned()),
                    Value::from(addon.title.clone()),
                    Value::from(addon.id.clone()),
                    addon.member.clone().map(Value::from).unwrap_or(Value::Null),
                    Value::from(kind.to_owned()),
                    Value::from(i64::from(addon.version)),
                    Value::from(package.digest.clone()),
                    Value::from(i64::from(manual)),
                ],
            ).await?;
        }
        tx.commit().await?;
        self.collect_objects(objects).await;
        Ok(())
    }

    pub async fn package_addons(
        &self,
        platform: &str,
        title: &str,
    ) -> Result<Vec<AddonSource>, GameCatalogError> {
        let connection = self.connection().await?;
        let mut rows = connection.query(
            "SELECT host, host_stamp, digest, addon_id, kind, version, member FROM package_addons
             WHERE platform = ?1 AND title = ?2 ORDER BY version DESC, digest, host_key, addon_id",
            [platform, title],
        ).await?;
        let mut sources = Vec::new();
        while let Some(row) = rows.next().await? {
            sources.push(AddonSource {
                host: PathBuf::from(row.get::<String>(0)?),
                stamp: row.get(1)?,
                digest: row.get(2)?,
                addon: PackageAddon {
                    title: title.to_owned(),
                    id: row.get(3)?,
                    kind: match row.get::<String>(4)?.as_str() {
                        "appupdate" => DepotType::AppUpdate,
                        _ => DepotType::AppContent,
                    },
                    version: row.get::<i64>(5)? as u32,
                    member: row.get(6)?,
                },
            });
        }
        Ok(sources)
    }
}
