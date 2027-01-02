use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

static PAYLOAD: [u8; 32768] = [0; 32768];

#[derive(Serialize, Deserialize)]
struct Block {
    file: u32,
    offset: u64,
    len: u32,
}

pub(super) struct Layout {
    disk: File,
    blocks: BTreeMap<u64, Block>,
    current: std::rc::Rc<std::cell::Cell<(u32, u64)>>,
}

impl Layout {
    pub(super) fn new(disk: File, current: std::rc::Rc<std::cell::Cell<(u32, u64)>>) -> Self {
        Self {
            disk,
            blocks: BTreeMap::new(),
            current,
        }
    }

    pub(super) fn allocate(mut dest: impl Write, len: u64) -> io::Result<()> {
        if len > u32::MAX as u64 {
            return Err(io::Error::other("FAT file too large"));
        }
        let mut left = len;
        while left > 0 {
            let count = dest.write(&PAYLOAD[..left.min(PAYLOAD.len() as u64) as usize])?;
            if count == 0 {
                return Err(io::ErrorKind::WriteZero.into());
            }
            left -= count as u64;
        }
        Ok(())
    }

    pub(super) fn finish(self, dir: &Path) -> io::Result<()> {
        self.disk.sync_all()?;
        let mut index = io::BufWriter::new(File::create_new(dir.join("index"))?);
        serde_json::to_writer(&mut index, &self.blocks)?;
        index.flush()?;
        index.get_ref().sync_all()?;
        File::create_new(dir.join("copied"))?.sync_all()
    }
}

impl Seek for Layout {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.disk.seek(pos)
    }
}
impl Read for Layout {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.disk.read(bytes)
    }
}
impl Write for Layout {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.as_ptr() != PAYLOAD.as_ptr() {
            return self.disk.write(bytes);
        }
        let position = self.disk.stream_position()?;
        let (file, offset) = self.current.get();
        self.blocks.insert(
            position,
            Block {
                file,
                offset,
                len: bytes.len() as u32,
            },
        );
        self.current.set((file, offset + bytes.len() as u64));
        self.disk.seek(SeekFrom::Current(bytes.len() as i64))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.disk.flush()
    }
}

pub struct RawImage {
    disk: File,
    copied: File,
    root: PathBuf,
    blocks: BTreeMap<u64, Block>,
    cached: Option<(u32, File)>,
}

impl RawImage {
    pub(super) fn open(root: &Path) -> io::Result<Self> {
        let disk = File::options()
            .read(true)
            .write(true)
            .open(root.join("sd.raw"))?;
        let len = disk.metadata()?.len();
        let mut blocks: BTreeMap<u64, Block> =
            serde_json::from_reader(io::BufReader::new(File::open(root.join("index"))?))?;
        for (&start, block) in &blocks {
            if block.len == 0 || block.len > 32768 || start.saturating_add(block.len as u64) > len {
                return Err(io::Error::other("invalid SD block index"));
            }
        }
        let mut copied = File::options()
            .read(true)
            .append(true)
            .open(root.join("copied"))?;
        let mut offsets = Vec::new();
        copied.read_to_end(&mut offsets)?;
        let (records, partial) = offsets.as_chunks::<8>();
        if !partial.is_empty() {
            copied.set_len((records.len() * 8) as u64)?;
        }
        for record in records {
            blocks.remove(&u64::from_le_bytes(*record));
        }
        Ok(Self {
            disk,
            copied,
            root: root.to_owned(),
            blocks,
            cached: None,
        })
    }

    fn source(&mut self, number: u32) -> io::Result<&mut File> {
        if self.cached.as_ref().is_none_or(|(id, _)| *id != number) {
            self.cached = Some((number, File::open(self.root.join(number.to_string()))?));
        }
        Ok(&mut self.cached.as_mut().unwrap().1)
    }

    fn span(&self, start: u64, end: u64) -> Option<u64> {
        if let Some((&pos, b)) = self.blocks.range(..=start).next_back()
            && pos + b.len as u64 > start
        {
            return Some(pos);
        }
        self.blocks.range(start..end).next().map(|(&pos, _)| pos)
    }

    fn copy_up(&mut self, pos: u64) -> io::Result<()> {
        let Block { file, offset, len } = self.blocks[&pos];
        let mut data = vec![0; len as usize];
        let source = self.source(file)?;
        source.seek(SeekFrom::Start(offset))?;
        source.read_exact(&mut data)?;
        self.disk.seek(SeekFrom::Start(pos))?;
        self.disk.write_all(&data)?;
        self.disk.sync_data()?;
        self.copied.write_all(&pos.to_le_bytes())?;
        self.copied.sync_data()?;
        self.blocks.remove(&pos);
        Ok(())
    }

    pub fn sync_all(&self) -> io::Result<()> {
        self.disk.sync_all()
    }
}

impl Seek for RawImage {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.disk.seek(pos)
    }
}
impl Read for RawImage {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let start = self.disk.stream_position()?;
        let end = start.saturating_add(bytes.len() as u64);
        let read = self.disk.read(bytes)?;
        let mut cursor = start;
        while cursor < start + read as u64 {
            let Some(pos) = self.span(cursor, end.min(start + read as u64)) else {
                break;
            };
            let Block { file, offset, len } = self.blocks[&pos];
            let from = cursor.max(pos);
            let to = (pos + len as u64).min(start + read as u64);
            let src = self.source(file)?;
            src.seek(SeekFrom::Start(offset + from - pos))?;
            src.read_exact(&mut bytes[(from - start) as usize..(to - start) as usize])?;
            cursor = to;
        }
        Ok(read)
    }
}
impl Write for RawImage {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.is_empty() {
            return Ok(0);
        }
        let start = self.disk.stream_position()?;
        let end = start
            .checked_add(bytes.len() as u64)
            .ok_or(io::ErrorKind::InvalidInput)?;
        while let Some(pos) = self.span(start, end) {
            self.copy_up(pos)?;
        }
        self.disk.seek(SeekFrom::Start(start))?;
        self.disk.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.disk.flush()
    }
}
