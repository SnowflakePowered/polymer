use crate::savegame::{SaveBlob, SaveRemoval};
use std::collections::BTreeMap;

use super::{
    AttachmentTips, GitOps, SaveAttachmentKind, SaveDepotId, SaveRefState, SaveTransition,
    SaveVersioning,
};
use crate::{Error, SaveRepo};
use gix::refs::transaction::{PreviousValue, RefLog};

tokio::task_local! {
    static MATERIALIZING: (SaveVersioning, SaveDepotId);
}

struct MaterializationJournal {
    depot: u64,
    old: Option<String>,
    target: Option<String>,
    attachments: AttachmentTips,
}

impl SaveVersioning {
    pub(crate) fn guard_install(
        &self,
        id: SaveDepotId,
    ) -> Result<Option<tokio::sync::MutexGuard<'_, ()>>, Error> {
        let replay = MATERIALIZING
            .try_with(|(history, expected)| {
                std::sync::Arc::ptr_eq(&history.inner, &self.inner).then_some(*expected)
            })
            .ok()
            .flatten();
        match replay {
            Some(expected) if expected != id => Err(Error::HistoryConflict(
                "unexpected save identity during restore".into(),
            )),
            Some(_) => Ok(None),
            None => self.try_profile_operation().map(Some),
        }
    }

    fn journal_ref(&self) -> String {
        crate::storage::operation::StorageOperation::journal_ref(self.inner.volume_id())
    }

    fn parse_journal_id(value: Option<String>) -> Result<Option<gix::ObjectId>, Error> {
        value
            .map(|value| {
                gix::ObjectId::from_hex(value.as_bytes())
                    .map_err(|error| Error::git("parse transaction object id", error))
            })
            .transpose()
    }

    fn write_journal(&self, transition: SaveTransition) -> Result<(), Error> {
        let after = transition.after;
        let journal = MaterializationJournal {
            depot: transition.depot.0,
            old: transition.before.map(|state| state.tip.to_string()),
            target: after.map(|state| state.tip.to_string()),
            attachments: after.map(|state| state.attachments).unwrap_or_default(),
        };
        self.write_journal_ref(&journal)
    }

    fn read_journal(&self) -> Result<Option<MaterializationJournal>, Error> {
        let repo = self.inner.repository().to_thread_local();
        let Some(tip) = GitOps::tip(&repo, &self.journal_ref())? else {
            return Ok(None);
        };
        let tree = Self::commit_tree(&repo, tip)?;
        let mut values = Self::tree_files(&repo, tree)?;
        let required = |values: &mut BTreeMap<String, Vec<u8>>, name: &str| {
            String::from_utf8(values.remove(name).ok_or_else(|| {
                Error::HistoryConflict(format!("profile transaction has no `{name}`"))
            })?)
            .map_err(|error| Error::git("decode profile transaction", error))
        };
        let optional = |values: &mut BTreeMap<String, Vec<u8>>, name: &str| {
            values
                .remove(name)
                .map(String::from_utf8)
                .transpose()
                .map_err(|error| Error::git("decode profile transaction", error))
        };
        Ok(Some(MaterializationJournal {
            depot: required(&mut values, "depot")?
                .parse()
                .map_err(|error| Error::git("parse profile transaction depot", error))?,
            old: optional(&mut values, "old")?,
            target: optional(&mut values, "target")?,
            attachments: AttachmentTips::collect(|kind| {
                Self::parse_journal_id(optional(&mut values, kind.as_str())?)
            })?,
        }))
    }

    fn write_journal_ref(&self, journal: &MaterializationJournal) -> Result<(), Error> {
        let repo = self.inner.repository().to_thread_local();
        let reference = self.journal_ref();
        let mut editor = repo
            .empty_tree()
            .edit()
            .map_err(|error| Error::git("edit profile transaction", error))?;
        let values = [
            ("depot", Some(journal.depot.to_string())),
            ("old", journal.old.clone()),
            ("target", journal.target.clone()),
        ]
        .into_iter()
        .chain(SaveAttachmentKind::ALL.into_iter().map(|kind| {
            (
                kind.as_str(),
                journal.attachments.get(kind).map(|id| id.to_string()),
            )
        }));
        for (name, value) in values {
            let Some(value) = value else { continue };
            GitOps::write_blob(
                &mut editor,
                name,
                value.as_bytes(),
                "write profile transaction value",
            )?;
        }
        let tree = GitOps::write_tree(editor, "write profile transaction tree")?;
        let ops = GitOps::new(&repo, GitOps::HISTORY);
        let commit = ops.commit(
            None,
            "Polymer profile materialization transaction",
            tree,
            std::iter::empty::<gix::ObjectId>(),
            "commit profile transaction",
        )?;
        ops.edit_refs(
            [GitOps::update_ref(
                reference.as_str(),
                PreviousValue::MustNotExist,
                commit,
                "polymer: materialization transaction",
            )?],
            "publish profile transaction",
        )
    }

    pub(super) fn ensure_no_pending_journal(&self) -> Result<(), Error> {
        self.inner.operation.ensure_ready()?;
        self.ensure_no_materialization()
    }

    pub(super) fn ensure_no_materialization(&self) -> Result<(), Error> {
        let repo = self.inner.repository().to_thread_local();
        if GitOps::tip(&repo, &self.journal_ref())?.is_some() {
            return Err(Error::HistoryConflict(
                "save materialization requires recovery".to_owned(),
            ));
        }
        Ok(())
    }

    fn clear_journal(&self) -> Result<(), Error> {
        let repo = self.inner.repository().to_thread_local();
        let reference = self.journal_ref();
        let Some(existing) = repo
            .try_find_reference(&reference)
            .map_err(|error| Error::git("find profile transaction", error))?
        else {
            return Ok(());
        };
        GitOps::new(&repo, GitOps::HISTORY).edit_refs(
            [GitOps::delete_ref(
                reference.as_str(),
                PreviousValue::MustExistAndMatch(existing.target().to_owned().into()),
                RefLog::AndReference,
            )?],
            "clear profile transaction",
        )
    }

    pub(super) async fn recover_locked<R: SaveRepo + ?Sized>(
        &self,
        owner: &R,
    ) -> Result<(), Error> {
        self.inner.operation.ensure_ready()?;
        let Some(journal) = self.read_journal()? else {
            return Ok(());
        };
        let transition = SaveTransition {
            depot: SaveDepotId(journal.depot),
            before: Self::parse_journal_id(journal.old)?.map(|tip| SaveRefState {
                tip,
                attachments: AttachmentTips::default(),
            }),
            after: Self::parse_journal_id(journal.target)?
                .map(|tip| -> Result<_, Error> {
                    Ok(SaveRefState {
                        tip,
                        attachments: journal.attachments,
                    })
                })
                .transpose()?,
        };
        let (old_files, new_files) = {
            let repo = self.inner.repository().to_thread_local();
            (
                transition
                    .before
                    .map(|state| Self::commit_files(&repo, state.tip))
                    .transpose()?
                    .unwrap_or_default(),
                transition
                    .after
                    .map(|state| Self::commit_files(&repo, state.tip))
                    .transpose()?
                    .unwrap_or_default(),
            )
        };
        let removal = SaveRemoval {
            id: transition.depot,
            deleting: transition.after.is_none(),
            paths: old_files
                .into_keys()
                .filter(|path| !new_files.contains_key(path))
                .collect(),
        };
        if transition.after.is_some() {
            let blobs = new_files.into_iter().map(|(path, bytes)| SaveBlob {
                target_path: path.into(),
                blake3: *blake3::hash(&bytes).as_bytes(),
                bytes,
            });
            let installed = MATERIALIZING
                .scope((self.clone(), transition.depot), async {
                    owner
                        .install_save(Box::pin(futures::stream::iter(blobs)))
                        .await
                })
                .await?;
            if installed.id != transition.depot {
                return Err(Error::HistoryConflict(
                    "unexpected installed save identity".into(),
                ));
            }
        }
        owner.remove_save_files(&removal)?;
        let repo = self.inner.repository().to_thread_local();
        self.install_save_refs(&repo, transition.depot, transition.after)?;
        self.inner
            .profile
            .set_save_tip(transition.depot.0, transition.after.map(|state| state.tip));
        self.inner
            .profile
            .commit_pending("Polymer profile save transition")?;
        self.clear_journal()
    }

    pub(super) async fn apply_transition_locked<R: SaveRepo + ?Sized>(
        &self,
        owner: &R,
        transition: SaveTransition,
    ) -> Result<(), Error> {
        self.ensure_no_pending_journal()?;
        self.write_journal(transition)?;
        self.recover_locked(owner).await
    }

    pub(crate) async fn recover<R: SaveRepo + ?Sized>(&self, owner: &R) -> Result<(), Error> {
        let _guard = self.inner.operation.gate.lock().await;
        self.recover_locked(owner).await
    }
}
