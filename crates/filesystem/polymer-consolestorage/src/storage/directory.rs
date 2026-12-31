use crate::{Error, MountableStorage};
use std::{collections::BTreeMap, sync::Arc};

pub type DirectoryPaths = BTreeMap<String, String>;

#[derive(serde::Serialize)]
pub struct DirectoryBuild {
    pub context: DirectoryPaths,
    pub saves: DirectoryPaths,
}

#[derive(Clone)]
pub struct DirectoryCodec {
    pub context: DirectoryPaths,
    pub build: Arc<dyn Fn(DirectoryBuild) -> Result<DirectoryPaths, Error> + Send + Sync>,
}

impl DirectoryCodec {
    pub fn directories(self, saves: DirectoryPaths) -> Result<DirectoryPaths, Error> {
        (self.build)(DirectoryBuild {
            context: self.context,
            saves,
        })
    }
}

pub struct DirectoryView {
    pub storage: Arc<dyn MountableStorage>,
    pub paths: DirectoryPaths,
}
