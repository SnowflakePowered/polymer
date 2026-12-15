use super::{LibraryApi, LibraryBackend};
use crate::library::LibraryReader;
use actix::{AtomicResponse, Context, Handler, ResponseActFuture, WrapFuture as _};
use base64::{Engine, engine::general_purpose::STANDARD};
use polymer_deno::polymer::library::*;
use polymer_library::MediaData;
use serde_json::Value;

impl Handler<MetadataAdd> for LibraryBackend {
    type Result = AtomicResponse<Self, Result<Value, LibraryError>>;

    fn handle(
        &mut self,
        MetadataAdd {
            parent_binary_id,
            input,
        }: MetadataAdd,
        _: &mut Context<Self>,
    ) -> Self::Result {
        let (catalog, scraping) = (self.catalog.clone(), self.scraping.clone());
        self.mutate(async move {
            let metadata = catalog
                .add_metadata(Self::uuid(&parent_binary_id)?, Self::metadata_input(input)?)
                .await
                .map_err(|error| error.to_string())?;
            let root = catalog
                .root_binary(metadata.parent_binary_id)
                .await
                .map_err(|error| error.to_string())?;
            scraping.publish_library_metadata(root, vec![metadata.key.clone()]);
            Ok::<_, LibraryError>(Self::metadata_value(&metadata))
        })
    }
}

impl Handler<MetadataUpdate> for LibraryBackend {
    type Result = AtomicResponse<Self, Result<Value, LibraryError>>;

    fn handle(
        &mut self,
        MetadataUpdate { id, input }: MetadataUpdate,
        _: &mut Context<Self>,
    ) -> Self::Result {
        let (catalog, scraping) = (self.catalog.clone(), self.scraping.clone());
        self.mutate(async move {
            let id = Self::uuid(&id)?;
            let (root, old) = catalog
                .metadata_owner(id)
                .await
                .map_err(|error| error.to_string())?;
            let metadata = catalog
                .update_metadata(id, Self::metadata_input(input)?)
                .await
                .map_err(|error| error.to_string())?;
            let mut keys = vec![old];
            if metadata.key != keys[0] {
                keys.push(metadata.key.clone());
            }
            scraping.publish_library_metadata(root, keys);
            Ok::<_, LibraryError>(Self::metadata_value(&metadata))
        })
    }
}

impl Handler<MetadataDelete> for LibraryBackend {
    type Result = AtomicResponse<Self, Result<(), LibraryError>>;

    fn handle(
        &mut self,
        MetadataDelete { id }: MetadataDelete,
        _: &mut Context<Self>,
    ) -> Self::Result {
        let (catalog, scraping) = (self.catalog.clone(), self.scraping.clone());
        self.mutate(async move {
            let id = Self::uuid(&id)?;
            let (root, key) = catalog
                .metadata_owner(id)
                .await
                .map_err(|error| error.to_string())?;
            catalog
                .remove_metadata(id)
                .await
                .map_err(|error| error.to_string())?;
            scraping.publish_library_metadata(root, vec![key]);
            Ok::<_, LibraryError>(())
        })
    }
}

impl Handler<MetadataReplace> for LibraryBackend {
    type Result = AtomicResponse<Self, Result<Value, LibraryError>>;

    fn handle(
        &mut self,
        MetadataReplace {
            parent_binary_id,
            source,
            inputs,
        }: MetadataReplace,
        _: &mut Context<Self>,
    ) -> Self::Result {
        let (catalog, scraping) = (self.catalog.clone(), self.scraping.clone());
        self.mutate(async move {
            let parent = Self::uuid(&parent_binary_id)?;
            let producer = format!("manual:{source}");
            let inputs = inputs
                .into_iter()
                .map(Self::metadata_input)
                .collect::<Result<Vec<_>, _>>()?;
            let mut keys = catalog
                .metadata_keys(parent, &producer)
                .await
                .map_err(|error| error.to_string())?;
            let metadata = catalog
                .replace_metadata(parent, &producer, inputs)
                .await
                .map_err(|error| error.to_string())?;
            keys.extend(metadata.iter().map(|metadata| metadata.key.clone()));
            let root = catalog
                .root_binary(parent)
                .await
                .map_err(|error| error.to_string())?;
            if !keys.is_empty() {
                scraping.publish_library_metadata(root, keys.into_iter().collect());
            }
            Ok::<_, LibraryError>(Value::Array(
                metadata.iter().map(Self::metadata_value).collect(),
            ))
        })
    }
}

impl Handler<MetadataSet> for LibraryBackend {
    type Result = AtomicResponse<Self, Result<(), LibraryError>>;

    fn handle(
        &mut self,
        MetadataSet {
            root_binary_id,
            key,
            value,
        }: MetadataSet,
        _: &mut Context<Self>,
    ) -> Self::Result {
        let catalog = self.catalog.clone();
        let scraping = self.scraping.clone();
        self.mutate(async move {
            let root = Self::uuid(&root_binary_id)?;
            catalog
                .set_user_metadata(root, key.clone(), value)
                .await
                .map_err(|error| error.to_string())?;
            scraping.publish_library_metadata(root, vec![key]);
            Ok::<_, LibraryError>(())
        })
    }
}

impl Handler<MigrationStage> for LibraryBackend {
    type Result = AtomicResponse<Self, Result<(), LibraryError>>;

    fn handle(
        &mut self,
        MigrationStage { producer, entries }: MigrationStage,
        _: &mut Context<Self>,
    ) -> Self::Result {
        let catalog = self.catalog.clone();
        let scraping = self.scraping.clone();
        self.mutate(async move {
            let changed = catalog
                .stage_migration(&producer, entries)
                .await
                .map_err(|error| error.to_string())?;
            for (root, keys) in changed {
                scraping.publish_library_metadata(root, keys);
            }
            Ok::<_, LibraryError>(())
        })
    }
}

impl Handler<crate::library::RecordPlay> for LibraryBackend {
    type Result = AtomicResponse<Self, ()>;

    fn handle(
        &mut self,
        crate::library::RecordPlay { launchable, event }: crate::library::RecordPlay,
        _: &mut Context<Self>,
    ) -> Self::Result {
        let (catalog, scraping) = (self.catalog.clone(), self.scraping.clone());
        AtomicResponse::new(Box::pin(
            async move {
                let recorded = async {
                    let binary = catalog.launchable(launchable).await?.binary_id;
                    let root = catalog.root_binary(binary).await?;
                    Ok::<_, polymer_library::GameCatalogError>((
                        root,
                        catalog.record_play(root, event).await?,
                    ))
                };
                match recorded.await {
                    Ok((_, [])) => {}
                    Ok((root, keys)) => scraping.publish_library_metadata(
                        root,
                        keys.iter().map(|key| (*key).to_owned()).collect(),
                    ),
                    Err(error) => tracing::warn!(%error, "could not record play statistics"),
                }
            }
            .into_actor(self),
        ))
    }
}

impl Handler<MetadataText> for LibraryReader {
    type Result = ResponseActFuture<Self, Result<String, LibraryError>>;

    fn handle(&mut self, MetadataText { id }: MetadataText, _: &mut Context<Self>) -> Self::Result {
        let catalog = self.catalog.clone();
        self.read(async move {
            catalog
                .metadata_text(Self::uuid(&id)?)
                .await
                .map_err(|error| {
                    let error = error.to_string();
                    if error.contains("media metadata does not have text") {
                        LibraryError::Type(error)
                    } else {
                        LibraryError::Generic(error)
                    }
                })
        })
    }
}

impl Handler<MetadataUrl> for LibraryReader {
    type Result = ResponseActFuture<Self, Result<String, LibraryError>>;

    fn handle(&mut self, MetadataUrl { id }: MetadataUrl, _: &mut Context<Self>) -> Self::Result {
        let catalog = self.catalog.clone();
        self.read(async move {
            let id = Self::uuid(&id)?;
            let media = catalog.media(id).await.map_err(|error| {
                let error = error.to_string();
                if error.contains("text metadata does not have a URL") {
                    LibraryError::Type(error)
                } else {
                    LibraryError::Generic(error)
                }
            })?;
            match media.data {
                MediaData::Inline(bytes) => Ok::<_, LibraryError>(format!(
                    "data:{};base64,{}",
                    media.media_type,
                    STANDARD.encode(bytes)
                )),
                MediaData::Object(_) => Ok(format!(
                    "library://media/{}",
                    blake3::Hash::from_bytes(media.content_blake3).to_hex()
                )),
            }
        })
    }
}
