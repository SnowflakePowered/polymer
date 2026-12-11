use polymer_deno::file_system_access::FileSystemAccess;
use serde_json::Value;
use std::path::PathBuf;

/// Host folders and files the user picked and handed to a plugin invocation.
pub(crate) struct Grants;

impl Grants {
    /// Gives the worker read access to each `{ "__grant": path }` in the arguments and marks its kind.
    pub(crate) fn arguments(access: &mut FileSystemAccess, value: &mut Value) {
        match value {
            Value::Array(values) => values
                .iter_mut()
                .for_each(|value| Self::arguments(access, value)),
            Value::Object(values) => match values.get("__grant").and_then(Value::as_str) {
                Some(path) => {
                    let path = PathBuf::from(path);
                    let kind = if path.is_dir() { "directory" } else { "file" };
                    values.insert("kind".into(), kind.into());
                    access.grant(path);
                }
                None => values
                    .values_mut()
                    .for_each(|value| Self::arguments(access, value)),
            },
            _ => {}
        }
    }
}

deno_core::extension!(polymer_grant,
    esm = [dir "grant/js", "00_grant.js"],
);

impl Grants {
    pub(crate) fn extension() -> deno_core::Extension {
        polymer_grant::init()
    }
}
