use crate::{EntryKind, Error, MountableStorage, Storage, savegame::SaveDepotId};
use std::collections::BTreeMap;
use zerocopy::byteorder::little_endian::{U16, U32, U64};
use zerocopy::{FromBytes, FromZeros, Immutable, IntoBytes, KnownLayout};

const INDEX: &str = "system/save/8000000000000000/0/imkvdb.arc";
const COUNTER: &str = "system/save/8000000000000000/0/lastPublishedId";
const MAX_RECORDS: usize = 4224;
const ACCOUNT: u8 = 1;
const DEVICE: u8 = 3;

#[derive(Clone, Copy, Debug, Eq, PartialEq, FromBytes, IntoBytes, Immutable, KnownLayout)]
#[repr(C)]
pub(super) struct Attribute {
    pub program: U64,
    high: U64,
    low: U64,
    static_id: U64,
    kind: u8,
    rank: u8,
    index: U16,
    reserved: [u8; 28],
}

impl Attribute {
    pub fn parse(path: &str) -> Result<Option<Self>, Error> {
        let parts: Vec<_> = path.split('/').collect();
        let (kind, user, title) = match parts.as_slice() {
            ["user", "save", "account", uid, title] if uid.len() == 32 => {
                let uid = u128::from_str_radix(uid, 16)
                    .ok()
                    .filter(|id| *id != 0)
                    .ok_or_else(|| Error::InvalidPath(path.into()))?;
                (ACCOUNT, uid, *title)
            }
            ["user", "save", "device", title] => (DEVICE, 0, *title),
            _ => return Ok(None),
        };
        let program =
            super::SwitchLayout::title_id(title).ok_or_else(|| Error::InvalidPath(path.into()))?;
        Ok(Some(Self {
            program: program.into(),
            high: ((user >> 64) as u64).into(),
            low: (user as u64).into(),
            kind,
            ..Self::new_zeroed()
        }))
    }

    pub fn logical(self) -> SaveDepotId {
        if self.kind == ACCOUNT
            && self.high.get() == 1
            && self.low.get() == 0
            && self.index.get() == 0
            && self.rank == 0
            && self.static_id.get() == 0
        {
            return SaveDepotId(self.program.get());
        }
        let digest = blake3::hash(self.as_bytes());
        SaveDepotId(u64::from_le_bytes(digest.as_bytes()[..8].try_into().unwrap()) | (1 << 63))
    }

    pub fn description(self) -> String {
        match self.kind {
            ACCOUNT => format!("Account {:016x}{:016x}", self.high.get(), self.low.get()),
            DEVICE => "Device".into(),
            kind => format!("Save type {kind}"),
        }
    }

    pub fn from_extra(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != 512 {
            return None;
        }
        let (mut key, _) = Self::read_from_prefix(bytes).ok()?;
        key.reserved.fill(0);
        (key.program.get() != 0).then_some(key)
    }

    pub fn extra(self) -> [u8; 512] {
        let mut data = [0; 512];
        data[..64].copy_from_slice(self.as_bytes());
        data[64..72].copy_from_slice(self.program.as_bytes());
        data
    }
}

#[derive(Clone, Copy, Debug, FromBytes, IntoBytes, Immutable, KnownLayout)]
#[repr(C)]
struct Record {
    magic: [u8; 4],
    key_size: U32,
    value_size: U32,
    key: Attribute,
    physical: U64,
    size: U64,
    field: U64,
    space: u8,
    state: u8,
    reserved: [u8; 38],
}

#[derive(Debug, Default)]
pub(super) struct Index {
    records: Vec<Record>,
    pub users: BTreeMap<u64, Attribute>,
    last: u64,
    dirty: bool,
}

impl Index {
    pub fn load(root: &dyn Storage) -> Result<Self, Error> {
        let mut index = Self::default();
        if root.exists(COUNTER) {
            if root.metadata(COUNTER)?.len != 8 {
                return Err(Error::InvalidPath(COUNTER.into()));
            }
            let data = root.read_bytes(COUNTER)?;
            index.last = u64::from_le_bytes(
                data.try_into()
                    .map_err(|_| Error::InvalidPath(COUNTER.into()))?,
            );
        }
        if root.exists(INDEX) {
            if root.metadata(INDEX)?.len > (12 + MAX_RECORDS * size_of::<Record>()) as u64 {
                return Err(Error::HistoryConflict("oversized Switch save index".into()));
            }
            index.decode(&root.read_bytes(INDEX)?)?;
        }
        if root.exists("user/save") {
            index.scan(root)?;
        }
        Ok(index)
    }

    fn scan(&mut self, root: &dyn Storage) -> Result<(), Error> {
        for entry in root.read_dir("user/save", false)? {
            if entry.metadata.kind != EntryKind::Directory || entry.name.len() != 16 {
                continue;
            }
            let Ok(id) = u64::from_str_radix(&entry.name, 16) else {
                continue;
            };
            if id != 0 {
                self.read_owner(root, id, &entry.path)?;
            }
        }
        Ok(())
    }

    fn decode(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let invalid = || Error::HistoryConflict("invalid Switch save index".into());
        if bytes.len() < 12 || &bytes[..8] != b"IMKV\0\0\0\0" {
            return Err(invalid());
        }
        let count = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        let records = <[Record]>::ref_from_bytes(&bytes[12..]).map_err(|_| invalid())?;
        if records.len() != count {
            return Err(invalid());
        }
        for record in records {
            if record.magic != *b"IMEN"
                || record.key_size.get() != 64
                || record.value_size.get() != 64
            {
                return Err(invalid());
            }
            if record.space == 1 {
                let id = record.physical.get();
                if id == 0 || id >= 1 << 63 {
                    return Err(invalid());
                }
                let mut key = record.key;
                key.reserved.fill(0);
                self.last = self.last.max(id);
                if self.users.insert(id, key).is_some() {
                    return Err(invalid());
                }
            }
        }
        self.records = records.to_vec();
        Ok(())
    }

    fn read_owner(&mut self, root: &dyn Storage, id: u64, path: &str) -> Result<(), Error> {
        for name in ["ExtraData0", "ExtraData1"] {
            let file = format!("{path}/{name}");
            if !root.exists(&file) || root.metadata(&file)?.len != 512 {
                continue;
            }
            let Some(key) = Attribute::from_extra(&root.read_bytes(&file)?) else {
                continue;
            };
            if self
                .users
                .insert(id, key)
                .is_some_and(|existing| existing != key)
            {
                return Err(Error::HistoryConflict(format!(
                    "conflicting Switch save metadata for {id:016x}"
                )));
            }
            self.last = self.last.max(id);
            break;
        }
        Ok(())
    }

    pub fn find(&self, id: SaveDepotId) -> Result<Option<(u64, Attribute)>, Error> {
        let mut found = self.users.iter().filter(|(_, key)| key.logical() == id);
        let owner = found.next().map(|(&number, &key)| (number, key));
        if found.next().is_some() {
            return Err(Error::HistoryConflict("ambiguous Switch save owner".into()));
        }
        Ok(owner)
    }

    pub fn allocate(&mut self, root: &dyn Storage, key: Attribute) -> Result<u64, Error> {
        if let Some((id, existing)) = self.find(key.logical())? {
            if existing != key {
                return Err(Error::HistoryConflict(
                    "conflicting Switch save identity".into(),
                ));
            }
            return Ok(id);
        }
        loop {
            self.last = self
                .last
                .checked_add(1)
                .filter(|id| *id < 1 << 63)
                .ok_or_else(|| Error::HistoryConflict("no free Switch save ID".into()))?;
            if self.users.contains_key(&self.last) {
                continue;
            }
            let path = format!("user/save/{:016x}", self.last);
            if !root.exists(&path)
                || root.read_dir(&path, true)?.all(|entry| {
                    entry.metadata.kind == EntryKind::Directory && entry.path == format!("{path}/0")
                })
            {
                break;
            }
        }
        self.users.insert(self.last, key);
        Ok(self.last)
    }

    pub fn remove(&mut self, id: u64) {
        self.users.remove(&id);
        self.records
            .retain(|record| record.space != 1 || record.physical.get() != id);
        self.dirty = true;
    }

    pub fn publish(&mut self, root: &dyn MountableStorage) -> Result<(), Error> {
        let mut records = self.records.clone();
        for (&id, &key) in &self.users {
            if records
                .iter()
                .any(|r| r.space == 1 && r.physical.get() == id)
            {
                continue;
            }
            if !root.exists(&format!("user/save/{id:016x}/ExtraData0")) {
                continue;
            }
            if records.iter().any(|r| r.key == key) {
                return Err(Error::HistoryConflict(
                    "duplicate Switch save attribute".into(),
                ));
            }
            records.push(Record {
                magic: *b"IMEN",
                key_size: 64.into(),
                value_size: 64.into(),
                key,
                physical: id.into(),
                space: 1,
                ..Record::new_zeroed()
            });
        }
        if !self.dirty && records.len() == self.records.len() {
            return Ok(());
        }
        if records.len() > MAX_RECORDS {
            return Err(Error::HistoryConflict("Switch save index is full".into()));
        }
        self.write(root, records)
    }

    fn write(
        &mut self,
        root: &dyn MountableStorage,
        mut records: Vec<Record>,
    ) -> Result<(), Error> {
        records.sort_by_key(|r| {
            (
                r.key.program.get(),
                r.key.kind,
                r.key.high.get(),
                r.key.low.get(),
                r.key.static_id.get(),
                r.key.index.get(),
                r.key.rank,
            )
        });
        let mut bytes = b"IMKV\0\0\0\0".to_vec();
        bytes.extend_from_slice(&(records.len() as u32).to_le_bytes());
        bytes.extend_from_slice(records.as_bytes());
        for (path, contents) in [
            (COUNTER, &self.last.to_le_bytes()[..]),
            (INDEX, bytes.as_slice()),
        ] {
            let stage = format!("{path}.{}", uuid::Uuid::new_v4());
            let result = (|| {
                let file = root.create(&stage)?;
                file.write_all_at(0, contents)?;
                file.sync()?;
                drop(file);
                root.rename(&stage, path)
            })();
            if let Err(error) = result {
                if root.exists(&stage) {
                    root.remove(&stage)?;
                }
                return Err(error);
            }
        }
        self.records = records;
        self.dirty = false;
        Ok(())
    }
}
