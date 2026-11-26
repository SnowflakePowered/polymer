//! Versioned persistence for bonds and reconnection metadata.

use std::{
    collections::BTreeMap,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use async_trait::async_trait;
use atomic_write_file::AtomicWriteFile;

use crate::transport::bredr::{LinkKey, LinkKeyStore};
use crate::{
    DeviceAddr, Error, Result, TransportKind,
    devices::{ProfileId, VendorProductId},
};

const STORE_VERSION: u32 = 1;

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct ControllerRecord {
    pub address: DeviceAddr,
    pub transport: TransportKind,
    pub profile_id: ProfileId,
    pub vendor_product: Option<VendorProductId>,
    pub link_key: Option<[u8; 16]>,
    pub link_key_type: Option<u8>,
    pub adapter_index: Option<usize>,
    pub auto_reconnect: bool,
    pub player_index: u8,
}

#[async_trait]
pub trait ControllerStore: Send + Sync {
    async fn records(&self) -> Result<Vec<ControllerRecord>>;
    async fn put(&self, record: ControllerRecord) -> Result<()>;
    async fn remove(&self, address: DeviceAddr) -> Result<()>;
}

#[derive(Default)]
pub struct MemoryControllerStore {
    records: Mutex<BTreeMap<String, ControllerRecord>>,
}

#[async_trait]
impl ControllerStore for MemoryControllerStore {
    async fn records(&self) -> Result<Vec<ControllerRecord>> {
        Ok(self
            .records
            .lock()
            .map_err(|_| Error::ChannelClosed)?
            .values()
            .cloned()
            .collect())
    }
    async fn put(&self, record: ControllerRecord) -> Result<()> {
        self.records
            .lock()
            .map_err(|_| Error::ChannelClosed)?
            .insert(key(record.address, record.transport), record);
        Ok(())
    }
    async fn remove(&self, address: DeviceAddr) -> Result<()> {
        self.records
            .lock()
            .map_err(|_| Error::ChannelClosed)?
            .retain(|_, record| record.address != address);
        Ok(())
    }
}

#[derive(Default, serde::Deserialize, serde::Serialize)]
struct StoreFile {
    version: u32,
    controllers: Vec<ControllerRecord>,
}

pub struct FileControllerStore {
    path: PathBuf,
    records: Mutex<BTreeMap<String, ControllerRecord>>,
}

pub struct SqliteControllerStore {
    connection: turso::Connection,
}

pub struct ControllerLinkKeyStore {
    store: Arc<dyn ControllerStore>,
    updates: tokio::sync::Mutex<()>,
}

impl ControllerLinkKeyStore {
    pub fn new(store: Arc<dyn ControllerStore>) -> Self {
        Self {
            store,
            updates: tokio::sync::Mutex::new(()),
        }
    }

    pub async fn register(&self, mut record: ControllerRecord) -> Result<()> {
        let _update = self.updates.lock().await;
        if let Some(existing) = self.store.records().await?.into_iter().find(|existing| {
            existing.address == record.address && existing.transport == record.transport
        }) {
            record.link_key = existing.link_key;
            record.link_key_type = existing.link_key_type;
            record.vendor_product = record.vendor_product.or(existing.vendor_product);
        }
        self.store.put(record).await
    }
}

#[async_trait]
impl LinkKeyStore for ControllerLinkKeyStore {
    async fn get(&self, addr: DeviceAddr) -> Result<Option<LinkKey>> {
        let _update = self.updates.lock().await;
        Ok(self
            .store
            .records()
            .await?
            .into_iter()
            .find(|record| record.address == addr && record.transport == TransportKind::BrEdr)
            .and_then(|record| {
                Some(LinkKey {
                    value: record.link_key?,
                    key_type: record.link_key_type?,
                })
            }))
    }
    async fn put(&self, addr: DeviceAddr, key: LinkKey) -> Result<()> {
        let _update = self.updates.lock().await;
        let mut record = self
            .store
            .records()
            .await?
            .into_iter()
            .find(|record| record.address == addr && record.transport == TransportKind::BrEdr)
            .unwrap_or(ControllerRecord {
                address: addr,
                transport: TransportKind::BrEdr,
                profile_id: ProfileId::new("unknown.bredr"),
                vendor_product: None,
                link_key: None,
                link_key_type: None,
                adapter_index: None,
                auto_reconnect: false,
                player_index: 0,
            });
        record.link_key = Some(key.value);
        record.link_key_type = Some(key.key_type);
        self.store.put(record).await
    }
    async fn remove(&self, addr: DeviceAddr) -> Result<()> {
        let _update = self.updates.lock().await;
        let Some(mut record) = self
            .store
            .records()
            .await?
            .into_iter()
            .find(|record| record.address == addr && record.transport == TransportKind::BrEdr)
        else {
            return Ok(());
        };
        record.link_key = None;
        record.link_key_type = None;
        self.store.put(record).await
    }
}

impl FileControllerStore {
    pub fn open(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        let file = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice::<StoreFile>(&bytes).map_err(|error| {
                Error::Store(format!("could not parse {}: {error}", path.display()))
            })?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => StoreFile {
                version: STORE_VERSION,
                controllers: Vec::new(),
            },
            Err(error) => return Err(error.into()),
        };
        if file.version != STORE_VERSION {
            return Err(Error::Store(format!(
                "unsupported controller store version {}",
                file.version
            )));
        }
        let records = file
            .controllers
            .into_iter()
            .map(|record| (key(record.address, record.transport), record))
            .collect();
        Ok(Self {
            path,
            records: Mutex::new(records),
        })
    }

    fn save(&self, records: &BTreeMap<String, ControllerRecord>) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let bytes = serde_json::to_vec_pretty(&StoreFile {
            version: STORE_VERSION,
            controllers: records.values().cloned().collect(),
        })
        .map_err(|error| Error::Store(error.to_string()))?;
        let mut writer = AtomicWriteFile::open(&self.path)?;
        writer.write_all(&bytes)?;
        writer.commit()?;
        Ok(())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl SqliteControllerStore {
    pub async fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let path = path
            .to_str()
            .ok_or_else(|| Error::Store(format!("input database path {} is not UTF-8", path.display())))?;
        let database = turso::Builder::new_local(path)
            .build()
            .await
            .map_err(Self::database_error)?;
        let connection = database.connect().map_err(Self::database_error)?;
        connection
            .busy_timeout(std::time::Duration::from_secs(5))
            .map_err(Self::database_error)?;
        connection
            .execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS bluetooth_controllers (
                    address        BLOB NOT NULL CHECK (length(address) = 6),
                    address_kind   TEXT NOT NULL CHECK (address_kind IN ('public', 'random')),
                    transport      TEXT NOT NULL CHECK (transport IN ('ble', 'br-edr')),
                    profile_id     TEXT NOT NULL,
                    link_key       BLOB CHECK (link_key IS NULL OR length(link_key) = 16),
                    link_key_type  INTEGER,
                    adapter_index  INTEGER CHECK (adapter_index IS NULL OR adapter_index >= 0),
                    auto_reconnect INTEGER NOT NULL CHECK (auto_reconnect IN (0, 1)),
                    player_index   INTEGER NOT NULL CHECK (player_index BETWEEN 0 AND 255),
                    vendor_id      INTEGER CHECK (vendor_id IS NULL OR vendor_id BETWEEN 0 AND 65535),
                    product_id     INTEGER CHECK (product_id IS NULL OR product_id BETWEEN 0 AND 65535),
                    CHECK ((vendor_id IS NULL) = (product_id IS NULL)),
                    PRIMARY KEY (address, address_kind, transport)
                ) STRICT;
                "#,
            )
            .await
            .map_err(Self::database_error)?;
        Ok(Self { connection })
    }

    fn database_error(error: turso::Error) -> Error {
        Error::Store(format!("input database error: {error}"))
    }

    const fn transport_name(transport: TransportKind) -> &'static str {
        match transport {
            TransportKind::Ble => "ble",
            TransportKind::BrEdr => "br-edr",
        }
    }

    fn transport(value: &str) -> Result<TransportKind> {
        match value {
            "ble" => Ok(TransportKind::Ble),
            "br-edr" => Ok(TransportKind::BrEdr),
            _ => Err(Error::Store(format!(
                "unknown Bluetooth transport '{value}' in input database"
            ))),
        }
    }

    const fn address_kind_name(kind: crate::AddressKind) -> &'static str {
        match kind {
            crate::AddressKind::Public => "public",
            crate::AddressKind::Random => "random",
        }
    }

    fn address_kind(value: &str) -> Result<crate::AddressKind> {
        match value {
            "public" => Ok(crate::AddressKind::Public),
            "random" => Ok(crate::AddressKind::Random),
            _ => Err(Error::Store(format!(
                "unknown Bluetooth address kind '{value}' in input database"
            ))),
        }
    }

    fn narrow<T: TryFrom<i64>>(value: Option<i64>, column: &str) -> Result<Option<T>> {
        value
            .map(|value| {
                T::try_from(value).map_err(|_| {
                    Error::Store(format!("Bluetooth {column} in input database is out of range"))
                })
            })
            .transpose()
    }

    fn record(row: &turso::Row) -> Result<ControllerRecord> {
        let address = row.get::<[u8; 6]>(0).map_err(Self::database_error)?;
        let kind = Self::address_kind(&row.get::<String>(1).map_err(Self::database_error)?)?;
        let transport = Self::transport(&row.get::<String>(2).map_err(Self::database_error)?)?;
        let integer = |index| row.get::<Option<i64>>(index).map_err(Self::database_error);
        let vendor_id = Self::narrow::<u16>(integer(9)?, "vendor ID")?;
        let product_id = Self::narrow::<u16>(integer(10)?, "product ID")?;
        Ok(ControllerRecord {
            address: DeviceAddr::new(address, kind),
            transport,
            profile_id: ProfileId::new(row.get::<String>(3).map_err(Self::database_error)?),
            vendor_product: vendor_id
                .zip(product_id)
                .map(|(vendor_id, product_id)| VendorProductId::new(vendor_id, product_id)),
            link_key: row
                .get::<Option<[u8; 16]>>(4)
                .map_err(Self::database_error)?,
            link_key_type: Self::narrow(integer(5)?, "link key type")?,
            adapter_index: Self::narrow(integer(6)?, "adapter index")?,
            auto_reconnect: row.get::<bool>(7).map_err(Self::database_error)?,
            player_index: Self::narrow(integer(8)?, "player index")?.unwrap_or_default(),
        })
    }
}

#[async_trait]
impl ControllerStore for SqliteControllerStore {
    async fn records(&self) -> Result<Vec<ControllerRecord>> {
        let mut rows = self
            .connection
            .query(
                r#"
                SELECT address, address_kind, transport, profile_id, link_key,
                       link_key_type, adapter_index, auto_reconnect, player_index,
                       vendor_id, product_id
                FROM bluetooth_controllers
                ORDER BY transport, address
                "#,
                (),
            )
            .await
            .map_err(Self::database_error)?;
        let mut records = Vec::new();
        while let Some(row) = rows.next().await.map_err(Self::database_error)? {
            records.push(Self::record(&row)?);
        }
        Ok(records)
    }

    async fn put(&self, record: ControllerRecord) -> Result<()> {
        let adapter_index = record
            .adapter_index
            .map(i64::try_from)
            .transpose()
            .map_err(|_| Error::Store("Bluetooth adapter index is out of range".to_owned()))?;
        self.connection
            .execute(
                r#"
                INSERT INTO bluetooth_controllers (
                    address, address_kind, transport, profile_id, link_key,
                    link_key_type, adapter_index, auto_reconnect, player_index,
                    vendor_id, product_id
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                ON CONFLICT (address, address_kind, transport) DO UPDATE SET
                    profile_id = excluded.profile_id,
                    link_key = excluded.link_key,
                    link_key_type = excluded.link_key_type,
                    adapter_index = excluded.adapter_index,
                    auto_reconnect = excluded.auto_reconnect,
                    player_index = excluded.player_index,
                    vendor_id = excluded.vendor_id,
                    product_id = excluded.product_id
                "#,
                turso::params![
                    record.address.bytes().as_slice(),
                    Self::address_kind_name(record.address.kind()),
                    Self::transport_name(record.transport),
                    record.profile_id.as_str(),
                    record.link_key.as_ref().map(<[u8; 16]>::as_slice),
                    record.link_key_type,
                    adapter_index,
                    record.auto_reconnect,
                    record.player_index,
                    record.vendor_product.map(|value| value.vendor_id),
                    record.vendor_product.map(|value| value.product_id),
                ],
            )
            .await
            .map_err(Self::database_error)?;
        Ok(())
    }

    async fn remove(&self, address: DeviceAddr) -> Result<()> {
        self.connection
            .execute(
                "DELETE FROM bluetooth_controllers WHERE address = ?1 AND address_kind = ?2",
                turso::params![
                    address.bytes().as_slice(),
                    Self::address_kind_name(address.kind())
                ],
            )
            .await
            .map_err(Self::database_error)?;
        Ok(())
    }
}

#[async_trait]
impl ControllerStore for FileControllerStore {
    async fn records(&self) -> Result<Vec<ControllerRecord>> {
        Ok(self
            .records
            .lock()
            .map_err(|_| Error::ChannelClosed)?
            .values()
            .cloned()
            .collect())
    }
    async fn put(&self, record: ControllerRecord) -> Result<()> {
        let mut records = self.records.lock().map_err(|_| Error::ChannelClosed)?;
        let mut updated = records.clone();
        updated.insert(key(record.address, record.transport), record);
        self.save(&updated)?;
        *records = updated;
        Ok(())
    }
    async fn remove(&self, address: DeviceAddr) -> Result<()> {
        let mut records = self.records.lock().map_err(|_| Error::ChannelClosed)?;
        let mut updated = records.clone();
        updated.retain(|_, record| record.address != address);
        self.save(&updated)?;
        *records = updated;
        Ok(())
    }
}

fn key(address: DeviceAddr, transport: TransportKind) -> String {
    format!("{transport:?}:{address}")
}
