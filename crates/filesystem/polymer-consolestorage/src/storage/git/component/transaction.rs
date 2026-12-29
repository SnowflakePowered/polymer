use super::*;

#[derive(serde::Serialize, serde::Deserialize)]
struct ReferenceChange {
    name: String,
    before: Option<String>,
    after: Option<String>,
}

impl ComponentHistory<'_> {
    pub(in crate::storage::git) fn journal_ref(&self) -> String {
        format!(
            "refs/consoles/component-transactions/v2/{}",
            self.storage.id().simple()
        )
    }

    pub(super) fn transition(
        &self,
        old_tip: gix::ObjectId,
        before: &[ComponentState],
        after: &[ComponentState],
    ) -> Result<(), Error> {
        let new_tip = self.compose(old_tip, before, after)?;
        let mut changes = Vec::new();
        let references = before
            .iter()
            .chain(after)
            .map(|state| &state.reference)
            .collect::<BTreeSet<_>>();
        for name in references {
            let old = before
                .iter()
                .find(|state| &state.reference == name)
                .map(|state| state.tip.to_string());
            let new = after
                .iter()
                .find(|state| &state.reference == name)
                .map(|state| state.tip.to_string());
            if old != new {
                changes.push(ReferenceChange {
                    name: name.clone(),
                    before: old,
                    after: new,
                });
            }
        }
        changes.push(ReferenceChange {
            name: self.storage.ref_name(),
            before: Some(old_tip.to_string()),
            after: Some(new_tip.to_string()),
        });
        let mut editor = self
            .repo
            .empty_tree()
            .edit()
            .map_err(|error| Error::git("create component transaction", error))?;
        GitOps::write_json(
            &mut editor,
            "transaction",
            &changes,
            "encode component transaction",
        )?;
        let tree = GitOps::write_tree(editor, "write component transaction")?;
        let journal = GitOps::new(self.repo, GitOps::STORAGE).commit(
            None,
            "Polymer pending component transition",
            tree,
            [old_tip, new_tip],
            "write component transaction commit",
        )?;
        *self.storage.inner.cache_ready.lock() = false;
        self.update_reference(&self.journal_ref(), None, Some(journal))?;
        self.recover()
    }

    fn update_reference(
        &self,
        name: &str,
        before: Option<gix::ObjectId>,
        after: Option<gix::ObjectId>,
    ) -> Result<(), Error> {
        let expected = before.map_or(PreviousValue::MustNotExist, |id| {
            PreviousValue::MustExistAndMatch(Target::Object(id))
        });
        let edit = match after {
            Some(id) => GitOps::update_ref(name, expected, id, "Polymer component transition")?,
            None => GitOps::delete_ref(name, expected, RefLog::AndReference)?,
        };
        GitOps::new(self.repo, GitOps::STORAGE).edit_refs([edit], "publish component reference")
    }

    pub(in crate::storage::git) fn recover(&self) -> Result<(), Error> {
        if GitOps::tip(
            self.repo,
            &self.storage.kind().deletion_ref(self.storage.id()),
        )?
        .is_some()
        {
            return Err(Error::HistoryConflict("NAND deletion is pending".into()));
        }
        let name = self.journal_ref();
        let Some(journal) = GitOps::tip(self.repo, &name)? else {
            return Ok(());
        };
        if !self.storage.inner.working.read().is_empty() {
            return Err(Error::HistoryConflict(
                "component recovery requires an empty working overlay".into(),
            ));
        }
        let tree = GitOps::commit_tree(self.repo, Some(journal))?;
        let changes: Vec<ReferenceChange> = GitOps::read_json(
            &tree,
            "transaction",
            "component transaction is missing",
            "read component transaction",
        )?;
        let volume = self.storage.ref_name();
        let target = changes
            .last()
            .filter(|change| change.name == volume)
            .and_then(|change| change.after.as_deref())
            .ok_or_else(|| {
                Error::HistoryConflict("component transaction has no NAND target".into())
            })?;
        let target = gix::ObjectId::from_hex(target.as_bytes())
            .map_err(|error| Error::git("decode NAND target", error))?;
        for change in &changes {
            self.recover_reference(change)?;
        }
        *self.storage.inner.cache_ready.lock() = false;
        self.storage
            .refresh_checkout_locked(self.repo, Some(target))?;
        self.update_reference(&name, Some(journal), None)?;
        *self.storage.inner.cache_ready.lock() = true;
        Ok(())
    }

    fn recover_reference(&self, change: &ReferenceChange) -> Result<(), Error> {
        if change.name != self.storage.ref_name() && !change.name.starts_with(&self.prefix()) {
            return Err(Error::HistoryConflict(
                "component transaction references another volume".into(),
            ));
        }
        let parse = |value: &Option<String>| {
            value
                .as_ref()
                .map(|value| {
                    gix::ObjectId::from_hex(value.as_bytes())
                        .map_err(|error| Error::git("decode component revision", error))
                })
                .transpose()
        };
        let before = parse(&change.before)?;
        let after = parse(&change.after)?;
        let current = GitOps::tip(self.repo, &change.name)?;
        if current == after {
            return Ok(());
        }
        if current != before {
            return Err(Error::HistoryConflict(format!(
                "component transaction conflicts with {}",
                change.name
            )));
        }
        self.update_reference(&change.name, before, after)
    }
}
