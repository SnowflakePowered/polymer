mod messages;
pub use messages::*;

use super::{ServiceCall, ServiceError};
use deno_core::{OpState, op2};
use deno_error::JsErrorBox;
use std::{cell::RefCell, rc::Rc};

impl ServiceError for StorageError {
    fn unavailable(error: actix::MailboxError) -> JsErrorBox {
        JsErrorBox::generic(format!("storage actor unavailable: {error}"))
    }
}

service_ops! {
    ConsoleStorage::consolestorage;
    #[serde]
    fn op_consolestorage_recover(#[string] platform: String, #[string] id: String)
        -> [StorageInspection] = recover(Recover { platform, id });
    #[serde]
    fn op_consolestorage_platforms() -> [Vec<StoragePlatform>] = platforms(Platforms);
    #[serde]
    fn op_consolestorage_inspect(#[string] platform: String, #[string] id: String)
        -> [StorageInspection] = inspect(Inspect { platform, id });
    #[serde]
    fn op_consolestorage_install(
        #[string] platform: String,
        #[string] id: String,
        #[string] path: String,
    ) -> [StorageArtifact] = install(Install {
        platform,
        id,
        path: path.into(),
    });
    #[serde]
    fn op_consolestorage_bootstrap(
        #[string] platform: String,
        #[string] id: String,
        #[serde] settings: serde_json::Value,
    ) -> [StorageInspection] = bootstrap(Bootstrap { platform, id, settings });
    #[serde]
    fn op_consolestorage_uninstall(
        #[string] platform: String,
        #[string] id: String,
        #[serde] ids: Vec<String>,
        #[string] revision: String,
    ) -> [Vec<StorageArtifact>] = uninstall(Uninstall {
        platform,
        id,
        ids,
        revision,
    });
    #[serde]
    fn op_consolestorage_plan_removal(
        #[string] platform: String,
        #[string] id: String,
        #[serde] ids: Vec<String>,
    ) -> [StorageRemovalPlan] = plan_removal(PlanRemoval { platform, id, ids });
    #[serde]
    fn op_consolestorage_list() -> [Vec<StorageVolume>] = list(List);
    fn op_consolestorage_supports(#[string] kind: String, #[string] platform: String)
        -> [bool] = supports(Supports { kind, platform });
    #[serde]
    fn op_consolestorage_create(
        #[string] kind: String,
        #[string] platform: String,
        #[string] label: Option<String>,
    ) -> [StorageVolume] = create(Create { kind, platform, label });
    fn op_consolestorage_delete(
        #[string] kind: String,
        #[string] platform: String,
        #[string] id: String,
    ) -> [()] = delete(Delete { kind, platform, id });
    #[serde]
    fn op_consolestorage_set_label(
        #[string] kind: String,
        #[string] platform: String,
        #[string] id: String,
        #[string] label: Option<String>,
    ) -> [StorageVolume] = set_label(SetLabel {
        kind,
        platform,
        id,
        label,
    });
    #[serde]
    fn op_consolestorage_fork(#[serde] volume: VolumeRef, #[string] label: Option<String>)
        -> [StorageVolume] = fork(Fork { volume, label });
    #[serde]
    fn op_consolestorage_saves(#[serde] volume: VolumeRef) -> [Vec<StorageSave>] =
        saves(ListSaves { volume });
    #[serde]
    fn op_consolestorage_save_history(#[serde] volume: VolumeRef, #[string] save: String)
        -> [Vec<StorageSaveCommit>] = save_history(SaveHistory { volume, save });
    #[serde]
    fn op_consolestorage_save_restore(
        #[serde] volume: VolumeRef,
        #[string] save: String,
        #[string] commit: String,
    ) -> [StorageSaveCommit] = restore_save(RestoreSave { volume, save, commit });
    #[serde]
    fn op_consolestorage_save_copy(
        #[serde] volume: VolumeRef,
        #[string] save: String,
        #[serde] destination: VolumeRef,
    ) -> [StorageSaveCommit] = copy_save(CopySave {
        volume,
        save,
        destination,
    });
    fn op_consolestorage_save_delete(#[serde] volume: VolumeRef, #[string] save: String)
        -> [()] = delete_save(DeleteSave { volume, save });
}
