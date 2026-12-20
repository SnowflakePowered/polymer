use super::{Image, ImageEntry, ImageEntryKind};
use crate::VfsResult;
use backhand::{FilesystemReader, InnerNode};
use std::{
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom},
    path::Component,
};

pub(super) struct SquashfsImage(FilesystemReader<'static>);

impl SquashfsImage {
    pub(super) fn open(file: File, offset: u64) -> VfsResult<Self> {
        FilesystemReader::from_reader_with_offset(BufReader::new(file), offset)
            .map(Self)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error).into())
    }
}

impl Image for SquashfsImage {
    fn entries(&self) -> VfsResult<Vec<ImageEntry>> {
        Ok(self
            .0
            .files()
            .enumerate()
            .map(|(id, node)| ImageEntry {
                path: node
                    .fullpath
                    .components()
                    .filter_map(|component| match component {
                        Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
                        _ => None,
                    })
                    .collect(),
                kind: match &node.inner {
                    InnerNode::File(file) => ImageEntryKind::File {
                        id: id as u64,
                        len: file.file_len() as u64,
                    },
                    InnerNode::Symlink(link) => {
                        ImageEntryKind::Symlink(link.link.to_string_lossy().into_owned())
                    }
                    _ => ImageEntryKind::Directory,
                },
            })
            .filter(|entry| !entry.path.is_empty())
            .collect())
    }

    fn read(&self, file: u64, offset: u64, buffer: &mut [u8]) -> VfsResult<usize> {
        let node = usize::try_from(file)
            .ok()
            .and_then(|id| self.0.root.nodes.get(id));
        let Some(InnerNode::File(file)) = node.map(|node| &node.inner) else {
            return Err(crate::VfsError::StaleNode);
        };
        let mut reader = self.0.file(file).reader();
        reader.seek(SeekFrom::Start(offset))?;
        let mut read = 0;
        while read < buffer.len() {
            match reader.read(&mut buffer[read..])? {
                0 => break,
                count => read += count,
            }
        }
        Ok(read)
    }
}
