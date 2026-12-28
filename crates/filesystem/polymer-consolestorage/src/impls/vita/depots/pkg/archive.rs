use crate::Error;
use crate::impls::sony::pkg::SonyPkg;
use crate::installable::{InstallContext, InstallPhase, Reporting};
use pkg2zip::{PkgReader, PkgType};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use zerocopy::byteorder::big_endian::{U32, U64};
use zerocopy::{FromBytes, Immutable, KnownLayout};

const MAX_INDEX: u32 = 64 * 1024 * 1024;
const MAX_METADATA: u64 = 1024 * 1024;

#[derive(FromBytes, Immutable, KnownLayout)]
#[repr(C)]
struct Header {
    magic: [u8; 8],
    metadata: U32,
    records: U32,
    metadata_size: U32,
    count: U32,
    size: U64,
    data: U64,
    length: U64,
    reserved: [u8; 144],
    extension: [u8; 4],
}

impl Header {
    fn check(file: &mut File) -> io::Result<()> {
        file.rewind()?;
        let header = Self::read_from_io(&mut *file)?;
        let size = file.metadata()?.len();
        if header.magic != *b"\x7fPKG\x80\0\0\x02"
            || header.extension != *b"\x7fext"
            || header.size.get() != size
            || header.data.get() > size - 32
            || header.length.get() > size - 32 - header.data.get()
            || header.count.get() > MAX_INDEX / 32
        {
            return Err(io::Error::other("invalid Vita PKG header"));
        }
        header.check_metadata(file)?;
        file.rewind()
    }

    fn check_metadata(&self, file: &mut File) -> io::Result<()> {
        let start = u64::from(self.metadata.get());
        let size = u64::from(self.metadata_size.get());
        if size > MAX_METADATA || start + size > self.data.get() {
            return Err(io::Error::other("invalid PKG metadata range"));
        }
        file.seek(SeekFrom::Start(start))?;
        let mut metadata = file.take(size);
        for _ in 0..self.records.get() {
            let tag = U32::read_from_io(&mut metadata)?.get();
            let len = U32::read_from_io(&mut metadata)?.get();
            let mut record = (&mut metadata).take(u64::from(len));
            if tag == 14 {
                let [_, length] = <[U32; 2]>::read_from_io(&mut record)?;
                if u64::from(length.get()) > MAX_METADATA {
                    return Err(io::Error::other("oversized Vita PKG metadata"));
                }
            }
            io::copy(&mut record, &mut io::sink())?;
            if record.limit() != 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        }
        Ok(())
    }
}

pub(in crate::impls::vita) enum PackageKind {
    Title,
    Theme,
}

pub(in crate::impls::vita) struct Archive<'a> {
    reader: PkgReader<&'a mut File>,
    total: u64,
}

impl<'a> Archive<'a> {
    pub fn read(file: &'a mut File, kind: PackageKind) -> Result<Self, Error> {
        Header::check(file).map_err(|e| Error::malformed("Vita PKG", e.to_string()))?;
        let reader =
            PkgReader::open(file).map_err(|e| Error::malformed("Vita PKG", e.to_string()))?;
        if !matches!(
            (kind, reader.pkg_type()),
            (
                PackageKind::Title,
                PkgType::VitaApp | PkgType::VitaPatch | PkgType::VitaDlc
            ) | (PackageKind::Theme, PkgType::VitaTheme)
        ) {
            return Err(Error::Unsupported("unsupported Vita package type".into()));
        }
        let total = Self::validate(&reader)?;
        SonyPkg::validate_entries(
            reader
                .items()
                .iter()
                .map(|item| (item.name.as_str(), item.is_file())),
        )?;
        Ok(Self { reader, total })
    }

    fn validate(reader: &PkgReader<&mut File>) -> Result<u64, Error> {
        let header = reader.header();
        let start = u64::from(header.items_offset);
        let end = start + u64::from(header.items_size);
        if header.items_size > MAX_INDEX
            || header.item_count > header.items_size / 32
            || end > header.enc_size
        {
            return Err(Error::malformed("Vita PKG", "invalid index range"));
        }
        let mut remaining = header.enc_size;
        let mut names = u64::from(header.items_size);
        for item in reader.items() {
            let name = u64::from(item.name_offset);
            let len = u64::from(item.name_size);
            if name < start
                || name + len > end
                || len > names
                || item.data_size > remaining
                || item.data_offset > header.enc_size - item.data_size
                || item.name.contains('\u{fffd}')
            {
                return Err(Error::malformed("Vita PKG", "invalid item range or name"));
            }
            remaining -= item.data_size;
            names -= len;
        }
        Ok(header.enc_size - remaining)
    }

    pub fn theme_assets(&self) -> Vec<String> {
        self.reader
            .items()
            .iter()
            .filter(|item| {
                item.is_file()
                    && (item.name == "theme.xml"
                        || matches!(
                            item.name
                                .rsplit_once('.')
                                .map(|(_, ext)| ext.to_ascii_lowercase())
                                .as_deref(),
                            Some("png" | "at3" | "at9" | "wav" | "ogg" | "mp3")
                        ))
            })
            .map(|item| item.name.clone())
            .collect()
    }

    pub fn content_id(&self) -> &str {
        &self.reader.header().raw_content_id
    }

    pub fn contains(&self, path: &str) -> bool {
        self.reader
            .items()
            .iter()
            .any(|item| item.is_file() && item.name == path)
    }

    pub fn metadata(&mut self, path: &str) -> Result<Vec<u8>, Error> {
        let index = self
            .reader
            .items()
            .iter()
            .position(|item| item.is_file() && item.name == path && item.data_size <= MAX_METADATA)
            .ok_or_else(|| Error::malformed(path, "missing or oversized Vita metadata"))?;
        self.reader
            .read_item_bytes(index, true)
            .map_err(|e| Error::malformed(path, e.to_string()))
    }

    pub fn extract(mut self, root: &Path, context: &InstallContext) -> io::Result<()> {
        context.phase(InstallPhase::Installing, self.total);
        for index in 0..self.reader.items().len() {
            let item = &self.reader.items()[index];
            let path = root.join(&item.name);
            if item.is_directory() {
                std::fs::create_dir_all(path)?;
                continue;
            }
            std::fs::create_dir_all(path.parent().unwrap())?;
            let mut output = Reporting {
                inner: File::create_new(path)?,
                context: context.clone(),
            };
            self.reader
                .stream_item(index, true, &mut output)
                .map_err(io::Error::other)?;
        }
        Ok(())
    }
}
