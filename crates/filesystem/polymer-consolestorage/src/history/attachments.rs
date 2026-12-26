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
        let root = GitOps::commit_tree(&repo, parent)?;
        let mut editor = root
            .edit()
            .map_err(|error| Error::git("edit notes tree", error))?;
        let blob = GitOps::write_blob(&mut editor, &path, &bytes, "write attachment")?;
        let tree = GitOps::write_tree(editor, "write notes tree")?;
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

    pub(crate) async fn describe_history(
        &self,
        depot: SaveDepotId,
        attachments: [(SaveAttachmentKind, Vec<u8>); 2],
    ) -> Result<(), Error> {
        for (kind, bytes) in attachments {
            if bytes.is_empty()
                || self
                    .attachment(depot, AttachmentScope::History, kind)?
                    .as_ref()
                    == Some(&bytes)
            {
                continue;
            }
            self.attach(
                depot,
                AttachmentScope::History,
                kind,
                Box::new(std::io::Cursor::new(bytes)),
            )
            .await?;
        }
        Ok(())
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
        let root = GitOps::commit_tree(&repo, Some(parent))?;
        if GitOps::read_blob(&root, &path, "read note")?.is_none() {
            return Ok(false);
        }
        let mut editor = root
            .edit()
            .map_err(|error| Error::git("edit notes tree", error))?;
        editor
            .remove_leaf(path)
            .map_err(|error| Error::git("remove note", error))?;
        let tree = GitOps::write_tree(editor, "write notes tree")?;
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
