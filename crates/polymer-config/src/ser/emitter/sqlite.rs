use std::io::Write;

use indexmap::IndexMap;

use crate::error::Error;

use super::{EmitResult, EmittedValue, Emitter, SectionRef};

struct Table {
    key: Box<str>,
    value: Box<str>,
    rows: IndexMap<Box<str>, String>,
}

/// An in-memory SQLite emitter backed by [`turso`]. Each section is a
/// two-column key-value table named by the section, whose `key` and `value`
/// attributes name its columns.
#[derive(Default)]
pub struct SqliteEmitter {
    tables: IndexMap<Box<str>, Table>,
    current: Option<Box<str>>,
}

impl SqliteEmitter {
    pub fn new() -> Self {
        Self::default()
    }

    fn identifier(name: &str) -> String {
        format!("\"{}\"", name.replace('"', "\"\""))
    }

    async fn write_database(&self, path: &str) -> turso::Result<()> {
        let database = turso::Builder::new_local(path)
            .experimental_without_rowid(true)
            .build()
            .await?;
        let connection = database.connect()?;
        for (name, table) in &self.tables {
            let (name, key, value) = (
                Self::identifier(name),
                Self::identifier(&table.key),
                Self::identifier(&table.value),
            );
            connection
                .execute(
                    &format!(
                        "CREATE TABLE {name} ({key} TEXT PRIMARY KEY, {value} TEXT) WITHOUT ROWID"
                    ),
                    (),
                )
                .await?;
            for (row, rendered) in &table.rows {
                connection
                    .execute(
                        &format!("INSERT INTO {name} VALUES (?, ?)"),
                        turso::params![row.as_ref(), rendered.as_str()],
                    )
                    .await?;
            }
        }
        let mut checkpoint = connection
            .query("PRAGMA wal_checkpoint(TRUNCATE)", ())
            .await?;
        while checkpoint.next().await?.is_some() {}
        Ok(())
    }
}

impl Emitter for SqliteEmitter {
    fn enter_section(&mut self, section: SectionRef<'_>) -> EmitResult<()> {
        if self.current.is_some() || section.repeated || self.tables.contains_key(section.name) {
            return Err(Error::emitter_message(format!(
                "SQLite table `{}` must be a single top-level section",
                section.path
            )));
        }
        let mut table = Table {
            key: "key".into(),
            value: "value".into(),
            rows: IndexMap::new(),
        };
        for attribute in section.attributes {
            let column = attribute.value.render()?.into();
            match attribute.key {
                "key" => table.key = column,
                "value" => table.value = column,
                other => {
                    return Err(Error::emitter_message(format!(
                        "SQLite table `{}` has unknown attribute `{other}`",
                        section.path
                    )));
                }
            }
        }
        self.tables.insert(section.name.into(), table);
        self.current = Some(section.name.into());
        Ok(())
    }

    fn write_value(&mut self, value: EmittedValue<'_>) -> EmitResult<()> {
        let table = self
            .current
            .as_ref()
            .and_then(|name| self.tables.get_mut(name))
            .ok_or_else(|| {
                Error::emitter_message("a SQLite value must be written inside a table")
            })?;
        table
            .rows
            .insert(value.key.into(), value.value.render()?.into_owned());
        Ok(())
    }

    fn exit_section(&mut self, section: SectionRef<'_>) -> EmitResult<()> {
        match self.current.take() {
            Some(entered) if entered.as_ref() == section.name => Ok(()),
            _ => Err(Error::emitter_message(format!(
                "exited SQLite table `{}` that was not active",
                section.name
            ))),
        }
    }

    fn finish(&mut self, writer: &mut dyn Write) -> EmitResult<()> {
        if let Some(table) = &self.current {
            return Err(Error::emitter_message(format!(
                "SQLite table `{table}` was not exited"
            )));
        }
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("output.sqlite3");
        let path_str = path
            .to_str()
            .ok_or_else(|| Error::NonUtf8Path(path.clone()))?;
        pollster::block_on(self.write_database(path_str)).map_err(Error::emitter)?;
        writer.write_all(&std::fs::read(&path)?)?;
        Ok(())
    }
}
