use super::{Image, ImageEntry, ImageEntryKind};
use crate::{VfsError, VfsResult};
use dwarfs::{
    Archive, ArchiveIndex, AsChunks, Dir, InodeKind, archive::IsInode, positioned_io::Slice,
};
use parking_lot::Mutex;
use std::{fs::File, io};

pub(super) struct DwarfsImage {
    index: ArchiveIndex,
    archive: Mutex<Archive<Slice<File>>>,
}

impl DwarfsImage {
    pub(super) fn open(file: File, offset: u64) -> VfsResult<Self> {
        let size = file.metadata()?.len().saturating_sub(offset);
        let (index, archive) = Archive::new(Slice::new(file, offset, Some(size)))
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        Ok(Self {
            index,
            archive: Mutex::new(archive),
        })
    }

    fn walk(directory: Dir<'_>, prefix: &[String], entries: &mut Vec<ImageEntry>) {
        for entry in directory.entries() {
            let mut path = prefix.to_vec();
            path.push(entry.name().to_owned());
            let kind = match entry.inode().classify() {
                InodeKind::Directory(child) => {
                    Self::walk(child, &path, entries);
                    ImageEntryKind::Directory
                }
                InodeKind::File(file) => ImageEntryKind::File {
                    id: u64::from(file.inode_num()),
                    len: file.as_chunks().total_size(),
                },
                InodeKind::Symlink(link) => ImageEntryKind::Symlink(link.target().to_owned()),
                _ => continue,
            };
            entries.push(ImageEntry { path, kind });
        }
    }
}

impl Image for DwarfsImage {
    fn entries(&self) -> VfsResult<Vec<ImageEntry>> {
        let mut entries = Vec::new();
        Self::walk(self.index.root(), &[], &mut entries);
        Ok(entries)
    }

    fn read(&self, file: u64, offset: u64, buffer: &mut [u8]) -> VfsResult<usize> {
        let file = u32::try_from(file)
            .ok()
            .and_then(|id| self.index.get_inode(id))
            .and_then(|inode| inode.as_file())
            .ok_or(VfsError::StaleNode)?;
        let mut archive = self.archive.lock();
        let (mut start, mut read) = (0_u64, 0);
        for chunk in file.as_chunks() {
            let end = start + u64::from(chunk.size());
            if end > offset + read as u64 {
                let data = chunk.read_cached(&mut archive).map_err(io::Error::from)?;
                let from = usize::try_from(offset + read as u64 - start).expect("within the chunk");
                let count = (data.len() - from).min(buffer.len() - read);
                buffer[read..read + count].copy_from_slice(&data[from..from + count]);
                read += count;
            }
            if read == buffer.len() {
                break;
            }
            start = end;
        }
        Ok(read)
    }
}
