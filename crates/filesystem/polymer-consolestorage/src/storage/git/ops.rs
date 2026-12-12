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
