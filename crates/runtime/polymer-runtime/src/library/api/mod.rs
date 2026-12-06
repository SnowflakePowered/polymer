mod games;
mod import;
mod metadata;
mod scraping;

use polymer_deno::polymer::library::LibraryError;
use polymer_library::{Game, Launchable, MediaData, Metadata, MetadataData, MetadataInput};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{LibraryBackend, LibraryReader};
use actix::{AtomicResponse, ResponseActFuture, WrapFuture};
use std::future::Future;

pub(crate) trait LibraryApi {
    fn uuid(value: &str) -> Result<Uuid, String> {
        if value.len() != 32
            || value
                .bytes()
                .any(|byte| !byte.is_ascii_hexdigit() || byte.is_ascii_uppercase())
        {
            return Err("UUIDs must use 32 lowercase hexadecimal characters".to_owned());
        }
        Uuid::parse_str(value).map_err(|error| format!("invalid UUID: {error}"))
    }

    fn metadata_input(value: Value) -> Result<MetadataInput, String> {
        serde_json::from_value(value).map_err(|error| format!("invalid metadata: {error}"))
    }

    fn game_value(game: &Game) -> Value {
        json!({
            "id": game.id.simple().to_string(),
            "platform": game.platform,
            "title": game.title,
            "launchables": game.launchables.iter().map(|launchable| {
                let mut value = Self::launchable_value(launchable);
                value["updates"] = json!(game.updates.get(&launchable.id).cloned().unwrap_or_default());
                value
            }).collect::<Vec<_>>(),
            "metadata": game.metadata.iter().map(Self::metadata_value).collect::<Vec<_>>(),
        })
    }

    fn launchable_value(launchable: &Launchable) -> Value {
        json!({
            "id": launchable.id.simple().to_string(),
            "binaryId": launchable.binary_id.simple().to_string(),
            "uri": launchable.identified.path,
            "serial": launchable.identified.serial,
            "titleId": launchable.identified.title_id,
            "parentBinaryId": launchable.identified.parent_binary_id.map(|id| id.simple().to_string()),
            "platform": launchable.identified.platform,
            "retroAchievements": launchable.retro_achievements.as_ref().map(|game| json!({
                "gameId": game.game_id,
                "hash": game.hash,
            })),
            "preparation": launchable.identified.manifest.as_ref().map(|manifest| json!({
                "state": if manifest.template.is_some() { "ready" } else if manifest.error.is_some() { "failed" } else { "pending" },
                "error": manifest.error,
            })),
        })
    }

    fn metadata_value(metadata: &Metadata) -> Value {
        let data = match &metadata.data {
            MetadataData::Scalar(value) => json!({ "kind": "scalar", "value": value }),
            MetadataData::Media {
                media_type,
                data,
                source_url,
                preview,
            } => json!({
                "kind": "media",
                "mediaType": media_type,
                "sourceUrl": source_url,
                "width": preview.as_ref().map(|preview| preview.width),
                "height": preview.as_ref().map(|preview| preview.height),
                "blurhash": preview.as_ref().map(|preview| &preview.blurhash),
                "storage": match data {
                    MediaData::Inline(_) => "inline",
                    MediaData::Object(_) => "object",
                },
            }),
        };
        json!({
            "id": metadata.id.simple().to_string(),
            "parentBinaryId": metadata.parent_binary_id.simple().to_string(),
            "key": metadata.key,
            "source": metadata.source,
            "producer": metadata.producer,
            "ordinal": metadata.ordinal,
            "data": data,
        })
    }
}

impl LibraryApi for LibraryBackend {}
impl LibraryApi for LibraryReader {}

impl LibraryReader {
    fn read<T: 'static, E: Into<LibraryError>>(
        &self,
        future: impl Future<Output = Result<T, E>> + 'static,
    ) -> ResponseActFuture<Self, Result<T, LibraryError>> {
        Box::pin(async move { future.await.map_err(Into::into) }.into_actor(self))
    }
}

impl LibraryBackend {
    fn mutate<T: 'static, E: Into<LibraryError>>(
        &self,
        future: impl Future<Output = Result<T, E>> + 'static,
    ) -> AtomicResponse<Self, Result<T, LibraryError>> {
        AtomicResponse::new(Box::pin(
            async move { future.await.map_err(Into::into) }.into_actor(self),
        ))
    }
}
