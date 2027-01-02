use crate::{
    FileNode, MaterializationScope, Metadata, OpenFile, OpenOptions, ResourceFactory, VfsError,
    VfsResult,
};
use polymer_patch::PatchOverlay;
use std::sync::Arc;

#[derive(Clone)]
pub struct PatchedFileFactory(pub Arc<PatchOverlay>);

impl ResourceFactory<dyn FileNode> for PatchedFileFactory {
    fn materialize_in(&self, _: &mut MaterializationScope) -> VfsResult<Arc<dyn FileNode>> {
        Ok(Arc::new(self.clone()))
    }
}
impl FileNode for PatchedFileFactory {
    fn metadata(&self) -> VfsResult<Metadata> {
        Ok(Metadata::file(self.0.size(), true))
    }
    fn open(&self, options: OpenOptions) -> VfsResult<Box<dyn OpenFile>> {
        VfsError::require_writable(!options.write && !options.truncate)?;
        Ok(Box::new(self.clone()))
    }
}
impl OpenFile for PatchedFileFactory {
    fn metadata(&self) -> VfsResult<Metadata> {
        FileNode::metadata(self)
    }
    fn read(&self, offset: u64, buffer: &mut [u8]) -> VfsResult<usize> {
        Ok(self.0.read_at(offset, buffer)?)
    }
    fn flush(&self) -> VfsResult<()> {
        Ok(())
    }
    fn sync(&self) -> VfsResult<()> {
        Ok(())
    }
}
