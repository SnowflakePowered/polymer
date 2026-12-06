use dashmap::DashMap;
use polymer_deno::polymer::{InstanceToken, PolymerNotification, PolymerNotificationSender};
use polymer_library::{GameCatalog, RetroAchievementsGame};
use polymer_pluginhost::runtime::PluginRuntimeHandle;
use polymer_retroachievements::{Relay, RelayEvent, RelayLaunch};
use serde_json::Value;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use tokio::sync::mpsc::UnboundedReceiver;

const CREDENTIAL: &str = "retroachievements";

/// A launch registered with the relay, waiting for the theme to start it.
pub(super) struct PreparedAchievements {
    launch: RelayLaunch,
    events: UnboundedReceiver<RelayEvent>,
    hardcore: bool,
}

#[derive(Clone, Default)]
pub(super) struct PreparedAchievementsStore {
    next: Arc<AtomicU64>,
    prepared: Arc<DashMap<String, PreparedAchievements>>,
}

impl PreparedAchievementsStore {
    pub(super) fn insert(&self, prepared: PreparedAchievements) -> String {
        let token = format!(
            "{:016x}",
            self.next.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
        );
        self.prepared.insert(token.clone(), prepared);
        token
    }

    pub(super) fn take(&self, token: &str) -> Option<PreparedAchievements> {
        self.prepared.remove(token).map(|(_, prepared)| prepared)
    }
}

impl PreparedAchievements {
    /// Registers an `onLaunch` with the relay when the game's configuration turned
    /// RetroAchievements on and it is active for the launch, and passes the relay address, or
    /// null, to the plugin.
    pub(super) async fn prepare(
        plugins: &PluginRuntimeHandle,
        plugin_id: &str,
        path: &[String],
        arguments: &mut [Value],
    ) -> Option<Self> {
        if !matches!(path, [name] if name == "onLaunch")
            && !matches!(path, [root, name] if root == "default" && name == "onLaunch")
        {
            return None;
        }
        let argument = arguments.first_mut()?.as_object_mut()?;
        let enabled = argument
            .get("credentials")
            .and_then(Value::as_array)
            .is_some_and(|credentials| credentials.iter().any(|id| id == CREDENTIAL));
        let options = if enabled {
            plugins.launch_credential(plugin_id, CREDENTIAL).await
        } else {
            None
        };
        let prepared = match options {
            Some(options) => match Relay::shared() {
                Ok(relay) => {
                    let (launch, events) = relay.register();
                    Some(Self {
                        launch,
                        events,
                        hardcore: options["hardcore"] == Value::Bool(true),
                    })
                }
                Err(error) => {
                    tracing::warn!(plugin = plugin_id, %error, "RetroAchievements is unavailable for this launch");
                    None
                }
            },
            None => None,
        };
        argument.insert(
            "retroAchievements".to_owned(),
            prepared.as_ref().map_or(
                Value::Null,
                |prepared| serde_json::json!({ "host": prepared.launch.host() }),
            ),
        );
        prepared
    }

    pub(super) fn hardcore(&self) -> bool {
        self.hardcore
    }

    /// Delivers the launch's session to its `LaunchInstance` and records the game it reports on
    /// the launchable, until the returned relay launch is dropped.
    pub(super) fn forward(
        self,
        token: InstanceToken,
        launchable: Option<uuid::Uuid>,
        catalog: Option<Arc<GameCatalog>>,
        notifications: PolymerNotificationSender,
    ) -> RelayLaunch {
        let Self {
            launch, mut events, ..
        } = self;
        tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                let (name, payload) = match event {
                    RelayEvent::Started { game_id, hash } => {
                        if let (Some(catalog), Some(launchable)) = (&catalog, launchable) {
                            let game = RetroAchievementsGame { game_id, hash };
                            if let Err(error) =
                                catalog.set_retro_achievements(launchable, &game).await
                            {
                                tracing::warn!(%error, "could not record the RetroAchievements game");
                            }
                        }
                        continue;
                    }
                    RelayEvent::Session(session) => {
                        ("achievementsessionchange", serde_json::to_value(session))
                    }
                    RelayEvent::Unlock(unlock) => ("achievement", serde_json::to_value(unlock)),
                };
                let Ok(payload) = payload else { continue };
                let event = serde_json::json!({
                    "instanceId": token,
                    "eventName": name,
                    "payload": payload,
                });
                if notifications
                    .send(PolymerNotification::EmulatorInstance(event))
                    .is_err()
                {
                    break;
                }
            }
        });
        launch
    }
}
