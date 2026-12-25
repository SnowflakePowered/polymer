use super::PfsFile;
use super::crypto::PfsCipher;
use std::collections::{HashMap, HashSet};
use std::io;
use zerocopy::byteorder::little_endian::{U16, U32, U64};
use zerocopy::{FromBytes, Immutable, IntoBytes, KnownLayout, Unaligned};

#[derive(FromBytes, IntoBytes, Immutable, KnownLayout, Unaligned, Clone)]
#[repr(C)]
struct Header {
    magic: [u8; 8],
    version: U32,
    image_spec: U16,
    key_id: U16,
    page_size: U32,
    order: U32,
    root_page: U32,
    salt: U32,
    unknown: U64,
    tail_size: U64,
    total_size: U64,
    root_icv: [u8; 20],
    header_icv: [u8; 20],
    signatures: [u8; 0x200],
    padding: [u8; 0x1A0],
}

#[derive(FromBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
struct Name {
    parent: U32,
    name: [u8; 68],
}

#[derive(FromBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
struct Info {
    index: U32,
    attributes: U16,
    padding: U16,
    size: U32,
    reserved: U32,
}

#[derive(FromBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
struct Page {
    parent: U32,
    kind: U32,
    count: U32,
    padding: U32,
    names: [Name; 9],
    infos: [Info; 10],
    hashes: [[u8; 20]; 10],
}

const _: () = assert!(size_of::<Header>() == FilesDb::PAGE);
const _: () = assert!(size_of::<Page>() == FilesDb::PAGE);

impl Name {
    fn text(&self) -> io::Result<&str> {
        let length = self
            .name
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(self.name.len());
        std::str::from_utf8(&self.name[..length])
            .ok()
            .filter(|name| !matches!(*name, "" | "." | "..") && !name.contains(['/', '\\']))
            .ok_or_else(|| FilesDb::malformed("invalid entry name"))
    }
}

/// The PFS directory tree, files.db.
pub(super) struct FilesDb {
    header: Header,
    data: Vec<u8>,
}

impl FilesDb {
    const PAGE: usize = 0x400;
    const ORDER: u32 = 10;
    const DIRECTORY: u16 = 0x8000;
    const UNENCRYPTED: u16 = 0x4000;
    const UNSIGNED: u16 = 0x2000;

    fn malformed(message: &str) -> io::Error {
        io::Error::new(io::ErrorKind::InvalidData, format!("files.db: {message}"))
    }

    pub fn read(data: Vec<u8>) -> io::Result<Self> {
        let (header, _) =
            Header::read_from_prefix(&data).map_err(|_| Self::malformed("truncated"))?;
        let valid = header.magic == *b"SCENGPFS"
            && matches!(header.version.get(), 3..=5)
            && header.page_size.get() as usize == Self::PAGE
            && header.order.get() == Self::ORDER
            && data.len().is_multiple_of(Self::PAGE)
            && data[Self::PAGE..]
                .as_chunks::<{ Self::PAGE }>()
                .0
                .iter()
                .filter_map(|bytes| Page::ref_from_bytes(bytes).ok())
                .all(|page| page.count.get() < Self::ORDER)
            && header.key_id.get() == 0
            && header.tail_size.get().checked_add(Self::PAGE as u64) == Some(data.len() as u64);
        if !valid {
            return Err(Self::malformed("unsupported header"));
        }
        if !matches!(header.image_spec.get(), 1 | 4) {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "files.db: only read-only gamedata PFS images are supported",
            ));
        }
        Ok(Self { header, data })
    }

    pub fn salt(&self) -> u32 {
        self.header.salt.get()
    }

    pub fn authenticate(&self, cipher: &PfsCipher) -> io::Result<()> {
        let mut signed = self.header.clone();
        signed.header_icv = [0; 20];
        signed.signatures[..0x100].fill(0);
        let icv = PfsCipher::mac(&cipher.secret(0), &[&signed.as_bytes()[..0x160]]);
        match icv == self.header.header_icv {
            true => Ok(()),
            false => Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "files.db: klicensee does not match this PFS image",
            )),
        }
    }

    fn entries(&self) -> impl Iterator<Item = (&Name, &Info)> {
        self.data[Self::PAGE..]
            .as_chunks::<{ Self::PAGE }>()
            .0
            .iter()
            .filter_map(|bytes| Page::ref_from_bytes(bytes).ok())
            .flat_map(|page| {
                page.names
                    .iter()
                    .zip(&page.infos)
                    .take(page.count.get() as usize)
            })
    }

    fn path(directories: &HashMap<u32, &Name>, entry: &Name) -> io::Result<String> {
        let mut parts = vec![entry.text()?];
        let mut parent = entry.parent.get();
        while parent != 0 {
            let directory = directories
                .get(&parent)
                .filter(|_| parts.len() <= directories.len())
                .ok_or_else(|| Self::malformed("broken directory chain"))?;
            parts.push(directory.text()?);
            parent = directory.parent.get();
        }
        parts.reverse();
        Ok(parts.join("/"))
    }

    fn directories(&self) -> io::Result<HashMap<u32, &Name>> {
        let mut directories = HashMap::new();
        for (name, info) in self
            .entries()
            .filter(|(_, info)| info.attributes.get() & Self::DIRECTORY != 0)
        {
            if directories.insert(info.index.get(), name).is_some() {
                return Err(Self::malformed("duplicate directory index"));
            }
        }
        Ok(directories)
    }

    pub fn tree(&self) -> io::Result<(Vec<String>, Vec<PfsFile>)> {
        let directories = self.directories()?;
        let folders = directories
            .values()
            .map(|name| Self::path(&directories, name))
            .collect::<io::Result<Vec<_>>>()?;
        let files = self.files(&directories)?;
        let mut seen = HashSet::new();
        if !folders
            .iter()
            .chain(files.iter().map(|file| &file.path))
            .all(|path| seen.insert(path.to_lowercase()))
        {
            return Err(Self::malformed("duplicate path"));
        }
        Ok((folders, files))
    }

    fn files(&self, directories: &HashMap<u32, &Name>) -> io::Result<Vec<PfsFile>> {
        self.entries()
            .filter(|(_, info)| info.attributes.get() & Self::DIRECTORY == 0)
            .filter(|(_, info)| info.attributes.get() != 0 || info.size.get() != 0)
            .map(|(name, info)| {
                Ok(PfsFile {
                    path: Self::path(directories, name)?,
                    size: info.size.get().into(),
                    encrypted: info.attributes.get() & Self::UNENCRYPTED == 0,
                    signed: info.attributes.get() & Self::UNSIGNED == 0,
                    table: info.index.get(),
                })
            })
            .collect()
    }
}
