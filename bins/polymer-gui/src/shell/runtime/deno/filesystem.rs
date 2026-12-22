use deno_core::{OpState, op2};
use deno_error::JsErrorBox;
use polymer_deno::file_system_access::FileSystemAccess;
use serde::Deserialize;
use std::{cell::RefCell, rc::Rc};

use crate::shell::document::SharedShellDocument;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum PickKind {
    Open,
    Save,
    Directory,
}

#[derive(Deserialize)]
#[cfg_attr(target_os = "android", allow(dead_code))]
pub(super) struct PickFilter {
    description: String,
    extensions: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(target_os = "android", allow(dead_code))]
pub(super) struct PickRequest {
    kind: PickKind,
    multiple: bool,
    suggested_name: Option<String>,
    start_in: Option<String>,
    filters: Vec<PickFilter>,
}

#[cfg(target_os = "android")]
#[op2]
#[serde]
pub(super) async fn op_fs_pick(
    _state: Rc<RefCell<OpState>>,
    #[serde] request: PickRequest,
) -> Result<Vec<String>, JsErrorBox> {
    let kind = match request.kind {
        PickKind::Open => "open",
        PickKind::Save => "save",
        PickKind::Directory => "directory",
    };
    crate::android::Activity::pick(kind, request.multiple, request.suggested_name.as_deref())
        .await
        .map_err(|error| JsErrorBox::generic(error.to_string()))
}

#[cfg(not(target_os = "android"))]
#[op2]
#[serde]
pub(super) async fn op_fs_pick(
    state: Rc<RefCell<OpState>>,
    #[serde] request: PickRequest,
) -> Result<Vec<String>, JsErrorBox> {
    let parent = state
        .borrow()
        .borrow::<SharedShellDocument>()
        .0
        .borrow()
        .dialog_parent();
    let mut dialog = rfd::AsyncFileDialog::new();
    if let Ok(Some(parent)) = parent.await {
        dialog = dialog.set_parent(&parent);
    }
    for filter in &request.filters {
        dialog = dialog.add_filter(&filter.description, &filter.extensions);
    }
    if let Some(directory) = request.start_in {
        dialog = dialog.set_directory(directory);
    }
    if let Some(name) = request.suggested_name {
        dialog = dialog.set_file_name(name);
    }
    let picked = match (request.kind, request.multiple) {
        (PickKind::Open, false) => dialog.pick_file().await.map(|file| vec![file]),
        (PickKind::Open, true) => dialog.pick_files().await,
        (PickKind::Save, _) => match dialog.save_file().await {
            Some(file) => {
                let path = file.path().to_owned();
                FileSystemAccess::blocking(move || {
                    std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(&path)
                        .map(drop)
                        .map_err(|error| FileSystemAccess::error(error, &path))
                })
                .await?;
                Some(vec![file])
            }
            None => None,
        },
        (PickKind::Directory, false) => dialog.pick_folder().await.map(|folder| vec![folder]),
        (PickKind::Directory, true) => dialog.pick_folders().await,
    };
    Ok(picked
        .unwrap_or_default()
        .into_iter()
        .map(|handle| handle.path().to_string_lossy().into_owned())
        .collect())
}

/// The directory the theme keeps its own files in, created on first use.
#[op2]
#[string]
pub(super) fn op_fs_storage(state: &mut OpState) -> Result<String, JsErrorBox> {
    let urls = state.borrow::<SharedShellDocument>().0.borrow().urls();
    let storage = urls
        .theme_storage()
        .ok_or_else(|| JsErrorBox::new("DOMExceptionSecurityError", "this theme has no storage"))?;
    std::fs::create_dir_all(storage).map_err(|error| FileSystemAccess::error(error, storage))?;
    Ok(storage.to_string_lossy().into_owned())
}
