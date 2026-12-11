use deno_core::{OpState, op2};
use deno_error::JsErrorBox;
use serde::Serialize;
use std::{
    cell::RefCell,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
    rc::Rc,
};

/// Which host paths the File System Access API may reach in a runtime.
pub enum FileSystemAccess {
    /// Every path a handle names, read and write.
    Full,
    /// Only paths beneath these roots, read-only.
    ReadOnly(Vec<PathBuf>),
}

#[derive(Serialize)]
struct DirectoryEntry {
    name: String,
    kind: &'static str,
}

impl FileSystemAccess {
    /// Lets this runtime read `root` and everything beneath it.
    pub fn grant(&mut self, root: PathBuf) {
        if let Self::ReadOnly(roots) = self {
            roots.push(root);
        }
    }

    /// The path, if this runtime may read it, or with `write`, change it.
    pub fn check(
        state: &Rc<RefCell<OpState>>,
        path: impl Into<PathBuf>,
        write: bool,
    ) -> Result<PathBuf, JsErrorBox> {
        let path = path.into();
        let allowed = match state.borrow().borrow::<Self>() {
            Self::Full => true,
            Self::ReadOnly(roots) => {
                !write
                    && !path.components().any(|component| {
                        matches!(component, Component::ParentDir | Component::CurDir)
                    })
                    && roots.iter().any(|root| path.starts_with(root))
            }
        };
        if !allowed {
            return Err(JsErrorBox::new(
                "DOMExceptionNotAllowedError",
                format!("{} is not accessible", path.display()),
            ));
        }
        Ok(path)
    }

    pub fn error(error: std::io::Error, path: &Path) -> JsErrorBox {
        let class = match error.kind() {
            ErrorKind::NotFound => "DOMExceptionNotFoundError",
            ErrorKind::PermissionDenied => "DOMExceptionNotAllowedError",
            ErrorKind::DirectoryNotEmpty => "DOMExceptionInvalidModificationError",
            _ => return JsErrorBox::generic(format!("{}: {error}", path.display())),
        };
        JsErrorBox::new(class, format!("{}: {error}", path.display()))
    }

    fn child(directory: &str, name: &str) -> Result<PathBuf, JsErrorBox> {
        let mut components = Path::new(name).components();
        let single = matches!(
            (components.next(), components.next()),
            (Some(Component::Normal(_)), None)
        );
        if !single || name.contains([':', '/', '\\']) {
            return Err(JsErrorBox::type_error(format!(
                "`{name}` is not a valid entry name"
            )));
        }
        Ok(Path::new(directory).join(name))
    }

    pub async fn blocking<T: Send + 'static>(
        work: impl FnOnce() -> Result<T, JsErrorBox> + Send + 'static,
    ) -> Result<T, JsErrorBox> {
        tokio::task::spawn_blocking(work)
            .await
            .map_err(JsErrorBox::from_err)?
    }
}

/// Resolves `name` inside `directory` as an entry of `kind`, creating it when asked.
#[op2]
#[string]
async fn op_fs_child(
    state: Rc<RefCell<OpState>>,
    #[string] directory: String,
    #[string] name: String,
    #[string] kind: String,
    create: bool,
) -> Result<String, JsErrorBox> {
    let path =
        FileSystemAccess::check(&state, FileSystemAccess::child(&directory, &name)?, create)?;
    FileSystemAccess::blocking(move || {
        match std::fs::metadata(&path) {
            Ok(metadata) if metadata.is_dir() == (kind == "directory") => {}
            Ok(_) => {
                return Err(JsErrorBox::new(
                    "DOMExceptionTypeMismatchError",
                    format!("{} is not a {kind}", path.display()),
                ));
            }
            Err(error) if error.kind() == ErrorKind::NotFound && create => {
                let created = match kind.as_str() {
                    "directory" => std::fs::create_dir(&path),
                    _ => std::fs::write(&path, []),
                };
                created.map_err(|error| FileSystemAccess::error(error, &path))?;
            }
            Err(error) => return Err(FileSystemAccess::error(error, &path)),
        }
        Ok(path.to_string_lossy().into_owned())
    })
    .await
}

#[op2]
#[serde]
async fn op_fs_entries(
    state: Rc<RefCell<OpState>>,
    #[string] directory: String,
) -> Result<Vec<DirectoryEntry>, JsErrorBox> {
    let path = FileSystemAccess::check(&state, directory, false)?;
    FileSystemAccess::blocking(move || {
        let entries =
            std::fs::read_dir(&path).map_err(|error| FileSystemAccess::error(error, &path))?;
        Ok(entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let kind = entry.file_type().ok()?;
                Some(DirectoryEntry {
                    name: entry.file_name().into_string().ok()?,
                    kind: if kind.is_dir() { "directory" } else { "file" },
                })
            })
            .collect())
    })
    .await
}

#[op2]
#[buffer]
async fn op_fs_read(
    state: Rc<RefCell<OpState>>,
    #[string] path: String,
) -> Result<Vec<u8>, JsErrorBox> {
    let path = FileSystemAccess::check(&state, path, false)?;
    FileSystemAccess::blocking(move || {
        std::fs::read(&path).map_err(|error| FileSystemAccess::error(error, &path))
    })
    .await
}

/// Milliseconds since the Unix epoch.
#[op2]
async fn op_fs_modified(
    state: Rc<RefCell<OpState>>,
    #[string] path: String,
) -> Result<f64, JsErrorBox> {
    let path = FileSystemAccess::check(&state, path, false)?;
    FileSystemAccess::blocking(move || {
        let modified = std::fs::metadata(&path)
            .and_then(|metadata| metadata.modified())
            .map_err(|error| FileSystemAccess::error(error, &path))?;
        Ok(modified
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |elapsed| elapsed.as_millis() as f64))
    })
    .await
}

/// Replaces a file's contents in one step, as a writable stream's `close()` requires.
#[op2]
async fn op_fs_write(
    state: Rc<RefCell<OpState>>,
    #[string] path: String,
    #[buffer(copy)] bytes: Vec<u8>,
) -> Result<(), JsErrorBox> {
    let path = FileSystemAccess::check(&state, path, true)?;
    FileSystemAccess::blocking(move || {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy())
            .unwrap_or_default();
        let swap = path.with_file_name(format!(".{name}.crswap"));
        std::fs::write(&swap, bytes)
            .and_then(|()| std::fs::rename(&swap, &path))
            .map_err(|error| {
                let _ = std::fs::remove_file(&swap);
                FileSystemAccess::error(error, &path)
            })
    })
    .await
}

#[op2]
async fn op_fs_remove(
    state: Rc<RefCell<OpState>>,
    #[string] directory: String,
    #[string] name: String,
    recursive: bool,
) -> Result<(), JsErrorBox> {
    let path = FileSystemAccess::check(&state, FileSystemAccess::child(&directory, &name)?, true)?;
    FileSystemAccess::blocking(move || {
        let metadata =
            std::fs::metadata(&path).map_err(|error| FileSystemAccess::error(error, &path))?;
        let removed = match (metadata.is_dir(), recursive) {
            (true, true) => std::fs::remove_dir_all(&path),
            (true, false) => std::fs::remove_dir(&path),
            (false, _) => std::fs::remove_file(&path),
        };
        removed.map_err(|error| FileSystemAccess::error(error, &path))
    })
    .await
}

deno_core::extension!(polymer_file_system_access,
    ops = [op_fs_child, op_fs_entries, op_fs_read, op_fs_modified, op_fs_write, op_fs_remove],
    esm = [dir "file_system_access/js", "file_system_access.js"],
    options = { access: FileSystemAccess },
    state = |state, options| state.put(options.access),
);

impl FileSystemAccess {
    pub fn extension(self) -> deno_core::Extension {
        polymer_file_system_access::init(self)
    }
}
