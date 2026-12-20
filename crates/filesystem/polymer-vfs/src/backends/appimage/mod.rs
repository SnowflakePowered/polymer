mod dwarfs;
mod squashfs;
mod tree;

use crate::{ApplicationBundle, MaterializationScope, ResourceFactory, VfsResult, Volume};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::Arc,
};
use zerocopy::{
    FromBytes, Immutable, KnownLayout,
    little_endian::{U16, U64},
};

/// A file system image an AppImage carries after its runtime.
trait Image: Send + Sync {
    fn entries(&self) -> VfsResult<Vec<ImageEntry>>;
    fn read(&self, file: u64, offset: u64, buffer: &mut [u8]) -> VfsResult<usize>;
}

struct ImageEntry {
    path: Vec<String>,
    kind: ImageEntryKind,
}

enum ImageEntryKind {
    Directory,
    File { id: u64, len: u64 },
    Symlink(String),
}

/// The start of a 64-bit ELF header, through the section header table fields.
#[derive(FromBytes, Immutable, KnownLayout)]
#[repr(C)]
struct ElfHeader {
    ident: [u8; 16],
    kind: U16,
    machine: U16,
    version: [u8; 4],
    entry: U64,
    program_offset: U64,
    section_offset: U64,
    flags: [u8; 4],
    header_size: U16,
    program_entry_size: U16,
    program_count: U16,
    section_entry_size: U16,
    section_count: U16,
}

/// Mounts the squashfs or DwarFS image of a type 2 AppImage read-only.
pub struct AppImageVolumeFactory {
    path: PathBuf,
}

impl AppImageVolumeFactory {
    const BYTES_USED: u64 = 40;
    const METADATA_SLOT: u64 = 128 * 1024;

    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// The image follows the runtime's section header table.
    fn open(&self) -> VfsResult<Box<dyn Image>> {
        let mut file = File::open(&self.path)?;
        let mut header = [0; size_of::<ElfHeader>()];
        file.read_exact(&mut header)?;
        let header = ElfHeader::ref_from_bytes(&header).expect("the buffer is header-sized");
        if !header.ident.starts_with(b"\x7fELF\x02") || &header.ident[8..11] != b"AI\x02" {
            return Err(Self::invalid("is not a type 2 AppImage"));
        }
        let offset = header.section_offset.get()
            + u64::from(header.section_entry_size.get()) * u64::from(header.section_count.get());
        match Self::magic(&mut file, offset)? {
            Some(false) => Ok(Box::new(dwarfs::DwarfsImage::open(file, offset)?)),
            Some(true) => match Self::metadata_payload(&mut file, offset)? {
                Some(payload) => Ok(Box::new(dwarfs::DwarfsImage::open(file, payload)?)),
                None => Ok(Box::new(squashfs::SquashfsImage::open(file, offset)?)),
            },
            None => Err(Self::invalid("holds neither a squashfs nor a DwarFS image")),
        }
    }

    /// Whether a squashfs image, or otherwise a DwarFS image, starts at `offset`.
    fn magic(file: &mut File, offset: u64) -> io::Result<Option<bool>> {
        let mut magic = [0; 6];
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut magic)?;
        Ok(match &magic {
            [b'h', b's', b'q', b's', ..] => Some(true),
            b"DWARFS" => Some(false),
            _ => None,
        })
    }

    /// uruntime can lead with a squashfs metadata image in a fixed slot and
    /// put the application's DwarFS image after it.
    fn metadata_payload(file: &mut File, offset: u64) -> io::Result<Option<u64>> {
        let mut used = [0; 8];
        file.seek(SeekFrom::Start(offset + Self::BYTES_USED))?;
        file.read_exact(&mut used)?;
        let payload = offset + Self::METADATA_SLOT;
        let fits = u64::from_le_bytes(used) <= Self::METADATA_SLOT;
        Ok((fits && Self::magic(file, payload).ok().flatten() == Some(false)).then_some(payload))
    }

    fn invalid(message: &str) -> crate::VfsError {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("the AppImage {message}"),
        )
        .into()
    }
}

impl ApplicationBundle for AppImageVolumeFactory {
    fn recognize(path: &Path) -> Option<Self> {
        let appimage = path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("appimage"));
        (appimage && path.is_file()).then(|| Self::new(path.to_owned()))
    }
}

impl ResourceFactory<dyn Volume> for AppImageVolumeFactory {
    fn materialize_in(&self, _scope: &mut MaterializationScope) -> VfsResult<Arc<dyn Volume>> {
        Ok(Arc::new(tree::ImageVolume::new(self.open()?)?))
    }
}
