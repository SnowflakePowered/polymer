use tokio::io::{AsyncRead, AsyncReadExt};

use super::{
    AttachmentInfo, AttachmentScope, GitOps, SaveAttachmentKind, SaveCommitId, SaveDepotId,
    SaveVersioning,
};
use crate::Error;

impl SaveVersioning {
    fn note_path(&self, depot: SaveDepotId, scope: AttachmentScope) -> Result<String, Error> {
        match scope {
            AttachmentScope::Commit(commit) => {
                self.ensure_member(depot, commit)?;
                let id = commit.to_string();
                Ok(format!("{}/{}", &id[..2], &id[2..]))
            }
            AttachmentScope::History => Ok("history".to_owned()),
        }
    }

    pub(crate) fn attachment(
        &self,
        depot: SaveDepotId,
        scope: AttachmentScope,
        kind: SaveAttachmentKind,
    ) -> Result<Option<Vec<u8>>, Error> {
        let path = self.note_path(depot, scope)?;
        let repo = self.inner.repository().to_thread_local();
        let refs = self.refs(depot);
        let Some(notes_tip) = GitOps::tip(&repo, refs.attachment(kind))? else {
            return Ok(None);
        };
        let tree = Self::commit_tree(&repo, notes_tip)?;
        Ok(Self::tree_files(&repo, tree)?.remove(&path))
    }

    pub(crate) async fn attach(
        &self,
        depot: SaveDepotId,
        scope: AttachmentScope,
        kind: SaveAttachmentKind,
        mut source: Box<dyn AsyncRead + Send + Unpin>,
    ) -> Result<AttachmentInfo, Error> {
        let mut bytes = Vec::new();
        source
            .read_to_end(&mut bytes)
            .await
            .map_err(|error| Error::Io {
                path: format!("{} attachment", kind.as_str()),
                source: error,
            })?;
        if kind.is_text() {
            std::str::from_utf8(&bytes).map_err(|error| {
                Error::HistoryConflict(format!("{} is not UTF-8: {error}", kind.as_str()))
            })?;
        }
        let _guard = self.inner.operation.gate.lock().await;
        self.ensure_no_pending_journal()?;
        let path = self.note_path(depot, scope)?;
        let repo = self.inner.repository().to_thread_local();
        let reference = self.refs(depot).attachment(kind).to_owned();
        let parent = GitOps::tip(&repo, &reference)?;
        let root = match parent {
            Some(parent) => repo
                .find_tree(Self::commit_tree(&repo, parent)?)
                .map_err(|error| Error::git("read notes tree", error))?,
            None => repo.empty_tree(),
        };
        let blob = repo
            .write_blob(&bytes)
            .map_err(|error| Error::git("write attachment", error))?
            .detach();
        let mut editor = root
            .edit()
            .map_err(|error| Error::git("edit notes tree", error))?;
        editor
            .upsert(path, gix::objs::tree::EntryKind::Blob, blob)
            .map_err(|error| Error::git("add note", error))?;
        let tree = editor
            .write()
            .map_err(|error| Error::git("write notes tree", error))?
            .detach();
        GitOps::new(&repo, GitOps::HISTORY).commit(
            Some(reference.as_str()),
            format!("Polymer {} for {scope}", kind.as_str()),
            tree,
            parent,
            "commit attachment note",
        )?;
        Ok(AttachmentInfo {
            object_id: SaveCommitId(blob),
            byte_length: bytes.len() as u64,
            media_type: if kind.is_text() {
                Some("text/plain; charset=utf-8")
            } else {
                detect_media_type(&bytes)
            },
        })
    }

    pub(super) async fn remove_attachment(
        &self,
        depot: SaveDepotId,
        scope: AttachmentScope,
        kind: SaveAttachmentKind,
    ) -> Result<bool, Error> {
        let _guard = self.inner.operation.gate.lock().await;
        self.ensure_no_pending_journal()?;
        let path = self.note_path(depot, scope)?;
        let repo = self.inner.repository().to_thread_local();
        let reference = self.refs(depot).attachment(kind).to_owned();
        let Some(parent) = GitOps::tip(&repo, &reference)? else {
            return Ok(false);
        };
        let root = repo
            .find_tree(Self::commit_tree(&repo, parent)?)
            .map_err(|error| Error::git("read notes tree", error))?;
        if !Self::tree_files(&repo, root.id)?.contains_key(&path) {
            return Ok(false);
        }
        let mut editor = root
            .edit()
            .map_err(|error| Error::git("edit notes tree", error))?;
        editor
            .remove_leaf(path)
            .map_err(|error| Error::git("remove note", error))?;
        let tree = editor
            .write()
            .map_err(|error| Error::git("write notes tree", error))?
            .detach();
        GitOps::new(&repo, GitOps::HISTORY).commit(
            Some(reference.as_str()),
            format!("Remove Polymer {} for {scope}", kind.as_str()),
            tree,
            [parent],
            "commit note removal",
        )?;
        Ok(true)
    }
}

fn detect_media_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if polymer_banner::ps2::Ps2Icon::parse(bytes).is_some() {
        Some(polymer_banner::ps2::Ps2Icon::MEDIA_TYPE)
    } else {
        None
    }
}
