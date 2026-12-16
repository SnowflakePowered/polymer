use std::time::{SystemTime, UNIX_EPOCH};

use gix::bstr::BStr;
use gix::refs::transaction::{Change, LogChange, PreviousValue, RefEdit, RefLog};
use gix::refs::{FullName, Target};

use crate::Error;

pub(crate) struct GitOps<'r> {
    repo: &'r gix::Repository,
    signature: gix::actor::Signature,
}

impl<'r> GitOps<'r> {
    pub(crate) const HISTORY: &'static str = "history@polymer.invalid";
    pub(crate) const STORAGE: &'static str = "storage@polymer.invalid";

    pub(crate) fn new(repo: &'r gix::Repository, email: &str) -> Self {
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let time = format!("{seconds} +0000");
        let signature = gix::actor::SignatureRef {
            name: BStr::new(b"Polymer"),
            email: BStr::new(email),
            time: &time,
        }
        .to_owned()
        .expect("Polymer generates a valid Git signature");
        Self { repo, signature }
    }

    pub(crate) fn tip(repo: &gix::Repository, name: &str) -> Result<Option<gix::ObjectId>, Error> {
        repo.try_find_reference(name)
            .map_err(|error| Error::git("find reference", error))
            .map(|reference| {
                reference.and_then(|reference| reference.try_id().map(|id| id.detach()))
            })
    }

    pub(crate) fn commit_tree(
        repo: &gix::Repository,
        tip: Option<gix::ObjectId>,
    ) -> Result<gix::Tree<'_>, Error> {
        match tip {
            Some(tip) => repo
                .find_commit(tip)
                .map_err(|error| Error::git("find commit", error))?
                .tree()
                .map_err(|error| Error::git("read commit tree", error)),
            None => Ok(repo.empty_tree()),
        }
    }

    pub(crate) fn read_blob(
        tree: &gix::Tree<'_>,
        path: &str,
        operation: &'static str,
    ) -> Result<Option<Vec<u8>>, Error> {
        let Some(entry) = tree
            .lookup_entry_by_path(path)
            .map_err(|error| Error::git(operation, error))?
        else {
            return Ok(None);
        };
        if entry.mode().kind() != gix::objs::tree::EntryKind::Blob {
            return Err(Error::HistoryConflict(format!("`{path}` is not a blob")));
        }
        tree.repo
            .find_blob(entry.oid())
            .map(|blob| Some(blob.data.clone()))
            .map_err(|error| Error::git(operation, error))
    }

    pub(crate) fn read_json<T: serde::de::DeserializeOwned>(
        tree: &gix::Tree<'_>,
        path: &str,
        missing: &str,
        operation: &'static str,
    ) -> Result<T, Error> {
        let bytes = Self::read_blob(tree, path, operation)?
            .ok_or_else(|| Error::HistoryConflict(missing.to_owned()))?;
        serde_json::from_slice(&bytes).map_err(|error| Error::git(operation, error))
    }

    pub(crate) fn write_blob(
        editor: &mut gix::object::tree::Editor<'_>,
        path: &str,
        bytes: &[u8],
        operation: &'static str,
    ) -> Result<gix::ObjectId, Error> {
        let blob = editor
            .repo
            .write_blob(bytes)
            .map_err(|error| Error::git(operation, error))?
            .detach();
        editor
            .upsert(path, gix::objs::tree::EntryKind::Blob, blob)
            .map_err(|error| Error::git(operation, error))?;
        Ok(blob)
    }

    pub(crate) fn write_text(
        editor: &mut gix::object::tree::Editor<'_>,
        path: &str,
        value: &str,
    ) -> Result<gix::ObjectId, Error> {
        Self::write_blob(editor, path, value.as_bytes(), "write metadata value")
    }

    pub(crate) fn write_json<T: serde::Serialize>(
        editor: &mut gix::object::tree::Editor<'_>,
        path: &str,
        value: &T,
        operation: &'static str,
    ) -> Result<gix::ObjectId, Error> {
        let json = serde_json::to_string(value).map_err(|error| Error::git(operation, error))?;
        Self::write_blob(editor, path, json.as_bytes(), operation)
    }

    pub(crate) fn write_tree(
        mut editor: gix::object::tree::Editor<'_>,
        operation: &'static str,
    ) -> Result<gix::ObjectId, Error> {
        editor
            .write()
            .map(|id| id.detach())
            .map_err(|error| Error::git(operation, error))
    }

    pub(crate) fn commit(
        &self,
        reference: Option<&str>,
        message: impl AsRef<str>,
        tree: gix::ObjectId,
        parents: impl IntoIterator<Item = impl Into<gix::ObjectId>>,
        operation: &'static str,
    ) -> Result<gix::ObjectId, Error> {
        let mut time = gix::date::parse::TimeBuf::default();
        let signature = self.signature.to_ref(&mut time);
        match reference {
            Some(reference) => self
                .repo
                .commit_as(signature, signature, reference, message, tree, parents)
                .map(|id| id.detach())
                .map_err(|error| Error::git(operation, error)),
            None => self
                .repo
                .new_commit_as(signature, signature, message, tree, parents)
                .map(|commit| commit.id)
                .map_err(|error| Error::git(operation, error)),
        }
    }

    pub(crate) fn update_ref(
        name: impl TryInto<FullName, Error: std::fmt::Display>,
        expected: PreviousValue,
        new: gix::ObjectId,
        message: &str,
    ) -> Result<RefEdit, Error> {
        Ok(RefEdit {
            change: Change::Update {
                log: LogChange {
                    mode: RefLog::AndReference,
                    force_create_reflog: true,
                    message: message.into(),
                },
                expected,
                new: Target::Object(new),
            },
            name: Self::full_name(name)?,
            deref: false,
        })
    }

    pub(crate) fn delete_ref(
        name: impl TryInto<FullName, Error: std::fmt::Display>,
        expected: PreviousValue,
        log: RefLog,
    ) -> Result<RefEdit, Error> {
        Ok(RefEdit {
            change: Change::Delete { expected, log },
            name: Self::full_name(name)?,
            deref: false,
        })
    }

    fn full_name(
        name: impl TryInto<FullName, Error: std::fmt::Display>,
    ) -> Result<FullName, Error> {
        name.try_into()
            .map_err(|error| Error::git("validate reference name", error))
    }

    pub(crate) fn edit_refs(
        &self,
        edits: impl IntoIterator<Item = RefEdit>,
        operation: &'static str,
    ) -> Result<(), Error> {
        let mut time = gix::date::parse::TimeBuf::default();
        self.repo
            .edit_references_as(edits, Some(self.signature.to_ref(&mut time)))
            .map(|_| ())
            .map_err(|error| Error::git(operation, error))
    }
}
