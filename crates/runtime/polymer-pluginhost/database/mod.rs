use deno_core::{OpState, Resource, op2};
use deno_error::JsErrorBox;
use serde_json::Map;
use std::{borrow::Cow, cell::RefCell, path::PathBuf, rc::Rc};
use turso::Value as SqlValue;

pub(crate) struct DatabaseOptions {
    path: PathBuf,
}

impl DatabaseOptions {
    pub(crate) fn for_plugin(directories: &polymer_library::Directories, plugin: &str) -> Self {
        Self {
            path: directories.plugin_database(plugin),
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CacheDatabase {
    key: String,
    path: String,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct GrantedDatabase {
    path: String,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum DatabaseFile {
    Cache(CacheDatabase),
    Granted(GrantedDatabase),
}

struct DatabaseConnection(turso::Connection);

impl Resource for DatabaseConnection {
    fn name(&self) -> Cow<'_, str> {
        "pluginDatabase".into()
    }
}

impl DatabaseConnection {
    fn error(error: impl std::fmt::Display) -> JsErrorBox {
        JsErrorBox::generic(error.to_string())
    }

    fn from_state(state: &Rc<RefCell<OpState>>, id: u32) -> Result<Rc<Self>, JsErrorBox> {
        state
            .borrow()
            .resource_table
            .get::<Self>(id)
            .map_err(Self::error)
    }

    fn values(value: serde_json::Value) -> Result<Vec<SqlValue>, JsErrorBox> {
        let serde_json::Value::Array(values) = value else {
            return Err(JsErrorBox::type_error("SQL parameters must be an array"));
        };
        values
            .into_iter()
            .map(|value| match value {
                serde_json::Value::Null => Ok(SqlValue::Null),
                serde_json::Value::Bool(value) => Ok(SqlValue::Integer(i64::from(value))),
                serde_json::Value::Number(value) if value.is_i64() => {
                    Ok(SqlValue::Integer(value.as_i64().unwrap()))
                }
                serde_json::Value::Number(value) if value.is_f64() => {
                    Ok(SqlValue::Real(value.as_f64().unwrap()))
                }
                serde_json::Value::String(value) => Ok(SqlValue::Text(value)),
                serde_json::Value::Array(values)
                    if values
                        .iter()
                        .all(|value| value.as_u64().is_some_and(|value| value <= 255)) =>
                {
                    Ok(SqlValue::Blob(
                        values
                            .into_iter()
                            .map(|value| value.as_u64().unwrap() as u8)
                            .collect(),
                    ))
                }
                _ => Err(JsErrorBox::type_error("unsupported SQL parameter value")),
            })
            .collect()
    }

    fn json(value: SqlValue) -> serde_json::Value {
        match value {
            SqlValue::Null => serde_json::Value::Null,
            SqlValue::Integer(value) => serde_json::Value::from(value),
            SqlValue::Real(value) => serde_json::Value::from(value),
            SqlValue::Text(value) => serde_json::Value::String(value),
            SqlValue::Blob(value) => {
                serde_json::Value::Array(value.into_iter().map(serde_json::Value::from).collect())
            }
        }
    }
}

#[op2]
async fn op_database_connect(
    state: Rc<RefCell<OpState>>,
    #[serde] file: Option<DatabaseFile>,
    read_only: bool,
) -> Result<u32, JsErrorBox> {
    let path = match file {
        Some(DatabaseFile::Cache(cache)) => state
            .borrow()
            .borrow::<crate::cache::CacheState>()
            .path(&cache.key, &cache.path)?,
        Some(DatabaseFile::Granted(_)) if !read_only => {
            return Err(JsErrorBox::type_error("granted databases are read-only"));
        }
        Some(DatabaseFile::Granted(granted)) => {
            polymer_deno::file_system_access::FileSystemAccess::check(&state, granted.path, false)?
        }
        None => state.borrow().borrow::<DatabaseOptions>().path.clone(),
    };
    if !read_only && let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(DatabaseConnection::error)?;
    }
    let database = turso::Builder::new_local(
        path.to_str()
            .ok_or_else(|| JsErrorBox::type_error("plugin database path is not UTF-8"))?,
    )
    .read_only(read_only)
    .experimental_without_rowid(true)
    .build()
    .await
    .map_err(DatabaseConnection::error)?;
    let connection = database.connect().map_err(DatabaseConnection::error)?;
    Ok(state
        .borrow_mut()
        .resource_table
        .add(DatabaseConnection(connection)))
}

#[op2(fast)]
fn op_database_close(state: &mut OpState, id: u32) -> Result<(), JsErrorBox> {
    state
        .resource_table
        .take::<DatabaseConnection>(id)
        .map_err(DatabaseConnection::error)?;
    Ok(())
}

#[op2]
async fn op_database_exec(
    state: Rc<RefCell<OpState>>,
    id: u32,
    #[string] sql: String,
) -> Result<(), JsErrorBox> {
    DatabaseConnection::from_state(&state, id)?
        .0
        .execute_batch(sql)
        .await
        .map_err(DatabaseConnection::error)
}

#[op2]
#[serde]
async fn op_database_run(
    state: Rc<RefCell<OpState>>,
    id: u32,
    #[string] sql: String,
    #[serde] params: serde_json::Value,
) -> Result<serde_json::Value, JsErrorBox> {
    let values = DatabaseConnection::values(params)?;
    let database = DatabaseConnection::from_state(&state, id)?;
    let connection = &database.0;
    let changed = connection
        .execute(sql, values)
        .await
        .map_err(DatabaseConnection::error)?;
    Ok(serde_json::json!({
        "changes": changed,
        "lastInsertRowid": connection.last_insert_rowid()
    }))
}

#[op2]
#[serde]
async fn op_database_all(
    state: Rc<RefCell<OpState>>,
    id: u32,
    #[string] sql: String,
    #[serde] params: serde_json::Value,
) -> Result<Vec<serde_json::Value>, JsErrorBox> {
    let values = DatabaseConnection::values(params)?;
    let database = DatabaseConnection::from_state(&state, id)?;
    let connection = &database.0;
    let mut rows = connection
        .query(sql, values)
        .await
        .map_err(DatabaseConnection::error)?;
    let columns = rows.column_names();
    let mut result = Vec::new();
    while let Some(row) = rows.next().await.map_err(DatabaseConnection::error)? {
        let mut value = Map::new();
        for (index, column) in columns.iter().enumerate() {
            value.insert(
                column.clone(),
                DatabaseConnection::json(row.get_value(index).map_err(DatabaseConnection::error)?),
            );
        }
        result.push(serde_json::Value::Object(value));
    }
    Ok(result)
}

deno_core::extension!(polymer_database,
    ops = [op_database_connect, op_database_close, op_database_exec, op_database_run, op_database_all],
    esm_entry_point = "ext:polymer_database/00_database.js",
    esm = [dir "database/js", "00_database.js"],
    options = { options: DatabaseOptions },
    state = |state, options| {
        state.put(options.options);
    },
);

pub(crate) fn extension(options: DatabaseOptions) -> deno_core::Extension {
    polymer_database::init(options)
}
