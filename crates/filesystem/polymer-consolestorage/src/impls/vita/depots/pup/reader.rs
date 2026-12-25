use super::sce::Spkg;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use zerocopy::byteorder::little_endian::{U32, U64};
use zerocopy::{FromBytes, FromZeros, Immutable, IntoBytes, KnownLayout};

#[derive(FromBytes, IntoBytes, Immutable, KnownLayout)]
#[repr(C)]
struct Header {
    magic: [u8; 8],
    package_version: U32,
    reserved: U32,
    firmware_version: U32,
    build: U32,
    count: U32,
    padding: [u8; 100],
}

#[derive(FromBytes, IntoBytes, Immutable, KnownLayout, Default)]
#[repr(C)]
struct Entry {
    id: U64,
    offset: U64,
    size: U64,
    flags: U64,
}

/// A partition image split across the PUP's update packages, in order.
pub(super) struct Partition {
    pub name: &'static str,
    pub packages: Vec<(u64, u64)>,
}

/// A Vita PSVUPDAT.PUP or PSP2UPDAT.PUP system update.
pub(super) struct Pup {
    pub file: File,
    pub version: String,
    pub partitions: Vec<Partition>,
}

impl Pup {
    const VERSION: u64 = 0x100;

    fn partition(kind: u8) -> Option<&'static str> {
        match kind {
            0x01 => Some("os0"),
            0x0A => Some("vs0"),
            0x17 => Some("sa0"),
            0x18 => Some("pd0"),
            _ => None,
        }
    }

    pub fn open(path: &Path) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let entries = Self::entries(&mut file)?;
        let mut version = None;
        let mut partitions: Vec<Partition> = Vec::new();
        for entry in &entries {
            let mut head = vec![0; entry.size.get().min(0x1000) as usize];
            file.seek(SeekFrom::Start(entry.offset.get()))?;
            file.read_exact(&mut head)?;
            if entry.id.get() == Self::VERSION {
                version = String::from_utf8(head)
                    .ok()
                    .map(|text| text.trim().to_owned());
            } else if let Some(name) = Spkg::kind(&head).and_then(Self::partition) {
                Self::group(&mut partitions, name, entry)?;
            }
        }
        if partitions.is_empty() {
            return Err(io::Error::other("PUP has no system partitions"));
        }
        Ok(Self {
            file,
            version: version
                .filter(|version| !version.is_empty())
                .ok_or_else(|| io::Error::other("PUP has no version"))?,
            partitions,
        })
    }

    fn entries(file: &mut File) -> io::Result<Vec<Entry>> {
        let length = file.metadata()?.len();
        let mut header = Header::new_zeroed();
        file.read_exact(header.as_mut_bytes())?;
        let count = header.count.get();
        if &header.magic[..5] != b"SCEUF" || count == 0 || count > 4096 {
            return Err(io::Error::other("invalid PUP header"));
        }
        (0..count)
            .map(|_| {
                let mut entry = Entry::default();
                file.read_exact(entry.as_mut_bytes())?;
                match entry.offset.get().checked_add(entry.size.get()) {
                    Some(end) if end <= length => Ok(entry),
                    _ => Err(io::Error::other("PUP entry exceeds file")),
                }
            })
            .collect()
    }

    fn group(partitions: &mut Vec<Partition>, name: &'static str, entry: &Entry) -> io::Result<()> {
        if entry.size.get() > Spkg::MAX_SIZE {
            return Err(io::Error::other("PUP package exceeds size limit"));
        }
        let package = (entry.offset.get(), entry.size.get());
        match partitions
            .iter_mut()
            .find(|partition| partition.name == name)
        {
            Some(partition) => partition.packages.push(package),
            None => partitions.push(Partition {
                name,
                packages: vec![package],
            }),
        }
        Ok(())
    }

    pub fn package(&mut self, (offset, size): (u64, u64)) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0; size as usize];
        self.file.seek(SeekFrom::Start(offset))?;
        self.file.read_exact(&mut bytes)?;
        Spkg::decrypt(&bytes)
    }
}
