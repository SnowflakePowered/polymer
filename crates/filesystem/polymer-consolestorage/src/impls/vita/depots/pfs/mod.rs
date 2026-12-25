mod crypto;
mod files;
mod install;
mod unicv;

use crypto::PfsCipher;
use files::FilesDb;
pub(crate) use install::PfsInstall;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use unicv::UnicvDb;
use zerocopy::byteorder::little_endian::U64;
use zerocopy::{FromBytes, Immutable, KnownLayout, Unaligned};

#[derive(FromBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
struct Rif {
    header: [u8; 8],
    account: U64,
    content_id: [u8; 0x30],
    key_table: [u8; 16],
    klicensee: [u8; 16],
}

/// A file listed in a PFS image's files.db, relative to the image root.
pub struct PfsFile {
    pub path: String,
    pub size: u64,
    pub encrypted: bool,
    signed: bool,
    table: u32,
}

impl PfsFile {
    fn protected(&self) -> bool {
        self.encrypted || self.signed
    }
}

/// A read-only gamedata PFS image (app, patch, or add-on content) as dumped by NoNpDrm.
pub struct VitaPfs {
    root: PathBuf,
    cipher: PfsCipher,
    unicv: UnicvDb,
    directories: Vec<String>,
    files: Vec<PfsFile>,
}

impl VitaPfs {
    const FAKE_ACCOUNT: u64 = 0x0123_4567_89AB_CDEF;
    pub const LICENSE_SIZE: usize = 512;

    /// The klicensee of a NoNpDrm fake license (`sce_sys/package/work.bin`).
    pub fn klicensee(rif: &[u8], content_id: &str) -> Option<[u8; 16]> {
        let (rif, _) = Rif::read_from_prefix(rif)
            .ok()
            .filter(|_| rif.len() == Self::LICENSE_SIZE)?;
        let named = rif.content_id.split(|&byte| byte == 0).next() == Some(content_id.as_bytes());
        (named && rif.account.get() == Self::FAKE_ACCOUNT).then_some(rif.klicensee)
    }

    fn unlock(root: &Path, klicensee: [u8; 16]) -> io::Result<(FilesDb, PfsCipher)> {
        let files_db = FilesDb::read(fs::read(root.join("sce_pfs/files.db"))?)?;
        let cipher = PfsCipher::new(klicensee, files_db.salt());
        files_db.authenticate(&cipher)?;
        Ok((files_db, cipher))
    }

    pub fn authenticate(root: &Path, klicensee: [u8; 16]) -> io::Result<()> {
        Self::unlock(root, klicensee).map(drop)
    }

    pub fn open(root: &Path, klicensee: [u8; 16]) -> io::Result<Self> {
        let (files_db, cipher) = Self::unlock(root, klicensee)?;
        let unicv = UnicvDb::read(fs::read(root.join("sce_pfs/unicv.db"))?)?;
        let (directories, files) = files_db.tree()?;
        files
            .iter()
            .filter(|file| file.size != 0 && file.protected())
            .try_for_each(|file| unicv.table_for(file).map(drop))?;
        Ok(Self {
            root: root.to_path_buf(),
            cipher,
            unicv,
            directories,
            files,
        })
    }

    pub fn directories(&self) -> impl Iterator<Item = &str> {
        self.directories.iter().map(String::as_str)
    }

    pub fn files(&self) -> impl Iterator<Item = &PfsFile> {
        self.files.iter()
    }

    pub fn decrypt(&self, file: &PfsFile, out: &mut impl Write) -> io::Result<()> {
        if file.size == 0 {
            return Ok(());
        }
        if !file.protected() {
            let copied = io::copy(
                &mut File::open(self.root.join(&file.path))?.take(file.size),
                out,
            )?;
            return match copied == file.size {
                true => Ok(()),
                false => Err(io::ErrorKind::UnexpectedEof.into()),
            };
        }
        let table = self.unicv.table_for(file)?;
        let secret = self.cipher.secret(file.table);
        let tweak = self.cipher.tweak(table, file.table);
        let sector_size = u64::from(table.sector_size);
        let mut input = File::open(self.root.join(&file.path))?;
        let mut buffer = vec![0; table.sector_size as usize];
        for sector in 0..table.sectors {
            let offset = u64::from(sector) * sector_size;
            let data = &mut buffer[..(file.size - offset).min(sector_size) as usize];
            input.read_exact(data)?;
            if file.signed
                && !PfsCipher::verify(
                    &secret,
                    sector,
                    data,
                    self.unicv.signature(file.table, table, sector)?,
                )
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{}: sector {sector} failed its integrity check", file.path),
                ));
            }
            if file.encrypted {
                self.cipher.decrypt(&tweak, offset, data);
            }
            out.write_all(data)?;
        }
        Ok(())
    }
}
