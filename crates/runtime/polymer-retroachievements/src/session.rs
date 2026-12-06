use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

const MEDIA: &str = "https://media.retroachievements.org";
const UNOFFICIAL: u32 = 5;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Achievement {
    pub id: u64,
    pub title: String,
    pub description: String,
    pub points: u32,
    pub badge_url: String,
    pub badge_locked_url: String,
    pub unofficial: bool,
    pub unlocked: Option<Unlocked>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Unlocked {
    pub at: String,
    pub hardcore: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SessionGame {
    pub id: u64,
    pub title: String,
    pub icon: String,
    pub hash: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Score {
    pub hardcore: u64,
    pub softcore: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AchievementSession {
    pub game: SessionGame,
    pub hardcore: bool,
    pub achievements: Vec<Achievement>,
    pub presence: Option<String>,
    pub score: Option<Score>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AchievementUnlock {
    pub achievement: Achievement,
    pub hardcore: bool,
    pub delayed: bool,
    pub remaining: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RelayEvent {
    /// The emulator started a session for this game and hash.
    Started {
        game_id: u64,
        hash: String,
    },
    Session(AchievementSession),
    Unlock(AchievementUnlock),
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WireAchievement {
    #[serde(rename = "ID")]
    id: u64,
    #[serde(default, deserialize_with = "SessionObserver::nullable")]
    title: String,
    #[serde(default, deserialize_with = "SessionObserver::nullable")]
    description: String,
    #[serde(default, deserialize_with = "SessionObserver::nullable")]
    points: u32,
    #[serde(default, deserialize_with = "SessionObserver::nullable")]
    flags: u32,
    #[serde(default, deserialize_with = "SessionObserver::nullable")]
    badge_name: String,
    #[serde(
        rename = "BadgeURL",
        default,
        deserialize_with = "SessionObserver::nullable"
    )]
    badge_url: String,
    #[serde(
        rename = "BadgeLockedURL",
        default,
        deserialize_with = "SessionObserver::nullable"
    )]
    badge_locked_url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WireSets {
    game_id: u64,
    #[serde(default, deserialize_with = "SessionObserver::nullable")]
    title: String,
    #[serde(default, deserialize_with = "SessionObserver::nullable")]
    image_icon_url: String,
    #[serde(default, deserialize_with = "SessionObserver::nullable")]
    sets: Vec<WireSet>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WireSet {
    #[serde(default, deserialize_with = "SessionObserver::nullable")]
    achievements: Vec<WireAchievement>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WirePatch {
    patch_data: WirePatchData,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WirePatchData {
    #[serde(rename = "ID")]
    id: u64,
    #[serde(default, deserialize_with = "SessionObserver::nullable")]
    title: String,
    #[serde(
        rename = "ImageIconURL",
        default,
        deserialize_with = "SessionObserver::nullable"
    )]
    image_icon_url: String,
    #[serde(default, deserialize_with = "SessionObserver::nullable")]
    achievements: Vec<WireAchievement>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WireStart {
    #[serde(default, deserialize_with = "SessionObserver::nullable")]
    unlocks: Vec<WireUnlock>,
    #[serde(default, deserialize_with = "SessionObserver::nullable")]
    hardcore_unlocks: Vec<WireUnlock>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WireUnlock {
    #[serde(rename = "ID")]
    id: u64,
    when: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WireAward {
    score: Option<u64>,
    softcore_score: Option<u64>,
    #[serde(rename = "AchievementID")]
    achievement_id: Option<u64>,
    achievements_remaining: Option<u32>,
}

/// Builds a launch's session from the `dorequest.php` requests and responses it relays.
/// Anything it cannot read only loses session data.
#[derive(Default)]
pub struct SessionObserver {
    game: Option<SessionGame>,
    achievements: Vec<Achievement>,
    unlocks: HashMap<u64, Unlocked>,
    started: bool,
    hardcore: bool,
    presence: Option<String>,
    score: Option<Score>,
}

impl SessionObserver {
    /// Observes one successful `dorequest.php` exchange: the request's query and form body,
    /// and the response body.
    pub fn observe(
        &mut self,
        query: Option<&str>,
        body: &[u8],
        response: &[u8],
    ) -> Vec<RelayEvent> {
        let params: HashMap<String, String> =
            url::form_urlencoded::parse(query.unwrap_or_default().as_bytes())
                .into_owned()
                .chain(url::form_urlencoded::parse(body).into_owned())
                .collect();
        let Ok(response) = serde_json::from_slice::<Value>(response) else {
            return Vec::new();
        };
        if response.get("Success") == Some(&Value::Bool(false)) {
            return Vec::new();
        }
        let param = |name: &str| params.get(name).map(String::as_str);
        let request = param("r").unwrap_or_default();
        let decoded = |error: serde_json::Error| {
            tracing::debug!(request, %error, "could not decode a RetroAchievements response");
            Vec::new()
        };
        match param("r") {
            Some("achievementsets") => serde_json::from_value::<WireSets>(response)
                .map(|sets| {
                    let achievements = sets
                        .sets
                        .into_iter()
                        .flat_map(|set| set.achievements)
                        .collect();
                    self.load(
                        sets.game_id,
                        sets.title,
                        sets.image_icon_url,
                        param("m"),
                        achievements,
                    )
                })
                .unwrap_or_else(decoded),
            Some("patch") => serde_json::from_value::<WirePatch>(response)
                .map(|patch| {
                    let data = patch.patch_data;
                    self.load(
                        data.id,
                        data.title,
                        data.image_icon_url,
                        param("m"),
                        data.achievements,
                    )
                })
                .unwrap_or_else(decoded),
            Some("startsession") => serde_json::from_value::<WireStart>(response)
                .map(|start| self.start(&params, start))
                .unwrap_or_else(decoded),
            Some("awardachievement") => serde_json::from_value::<WireAward>(response)
                .map(|award| self.award(&params, award))
                .unwrap_or_else(decoded),
            Some("ping") => self.ping(param("m")),
            _ => Vec::new(),
        }
    }

    fn session(&self) -> Vec<RelayEvent> {
        if !self.started {
            return Vec::new();
        }
        vec![RelayEvent::Session(AchievementSession {
            game: self.game.clone().unwrap_or_default(),
            hardcore: self.hardcore,
            achievements: self.achievements.clone(),
            presence: self.presence.clone(),
            score: self.score,
        })]
    }

    fn load(
        &mut self,
        id: u64,
        title: String,
        icon: String,
        hash: Option<&str>,
        achievements: Vec<WireAchievement>,
    ) -> Vec<RelayEvent> {
        let hash = hash
            .map(str::to_owned)
            .or_else(|| self.game.as_ref().map(|game| game.hash.clone()))
            .unwrap_or_default();
        self.game = Some(SessionGame {
            id,
            title,
            icon: Self::media(&icon, "Images", ""),
            hash,
        });
        self.achievements = achievements
            .into_iter()
            .map(|achievement| Achievement {
                id: achievement.id,
                unlocked: self.unlocks.get(&achievement.id).cloned(),
                badge_url: Self::media(&achievement.badge_url, "Badge", &achievement.badge_name),
                badge_locked_url: Self::media(
                    &achievement.badge_locked_url,
                    "Badge",
                    &format!("{}_lock", achievement.badge_name),
                ),
                title: achievement.title,
                description: achievement.description,
                points: achievement.points,
                unofficial: achievement.flags == UNOFFICIAL,
            })
            .collect();
        self.session()
    }

    fn start(&mut self, params: &HashMap<String, String>, start: WireStart) -> Vec<RelayEvent> {
        let Some(game_id) = params.get("g").and_then(|id| id.parse().ok()) else {
            return Vec::new();
        };
        let hash = params.get("m").cloned().unwrap_or_default();
        let unlocks = start
            .unlocks
            .into_iter()
            .map(|unlock| (unlock, false))
            .chain(
                start
                    .hardcore_unlocks
                    .into_iter()
                    .map(|unlock| (unlock, true)),
            );
        for (unlock, hardcore) in unlocks {
            let at = Self::timestamp(unlock.when);
            self.unlocks.insert(unlock.id, Unlocked { at, hardcore });
        }
        match &mut self.game {
            Some(game) => {
                if !hash.is_empty() {
                    game.hash.clone_from(&hash);
                }
            }
            game => {
                *game = Some(SessionGame {
                    id: game_id,
                    hash: hash.clone(),
                    ..SessionGame::default()
                });
            }
        }
        for achievement in &mut self.achievements {
            achievement.unlocked = self.unlocks.get(&achievement.id).cloned();
        }
        self.started = true;
        self.hardcore = params.get("h").is_some_and(|value| value == "1");
        let hash = self
            .game
            .as_ref()
            .map(|game| game.hash.clone())
            .unwrap_or_default();
        let mut events = Vec::new();
        if !hash.is_empty() {
            events.push(RelayEvent::Started { game_id, hash });
        }
        events.extend(self.session());
        events
    }

    fn award(&mut self, params: &HashMap<String, String>, award: WireAward) -> Vec<RelayEvent> {
        let Some(id) = award
            .achievement_id
            .or_else(|| params.get("a").and_then(|id| id.parse().ok()))
        else {
            return Vec::new();
        };
        let hardcore = params.get("h").is_some_and(|value| value == "1");
        let unlocked = Unlocked {
            at: jiff::Timestamp::now().to_string(),
            hardcore,
        };
        self.unlocks.insert(id, unlocked.clone());
        if let (Some(hardcore), Some(softcore)) = (award.score, award.softcore_score) {
            self.score = Some(Score { hardcore, softcore });
        }
        let mut events = Vec::new();
        if let Some(achievement) = self
            .achievements
            .iter_mut()
            .find(|achievement| achievement.id == id)
        {
            achievement.unlocked = Some(unlocked);
            events.push(RelayEvent::Unlock(AchievementUnlock {
                achievement: achievement.clone(),
                hardcore,
                delayed: params
                    .get("o")
                    .and_then(|seconds| seconds.parse::<u64>().ok())
                    .is_some_and(|seconds| seconds > 0),
                remaining: award.achievements_remaining,
            }));
        }
        events.extend(self.session());
        events
    }

    fn ping(&mut self, presence: Option<&str>) -> Vec<RelayEvent> {
        let Some(presence) = presence.filter(|presence| self.presence.as_deref() != Some(presence))
        else {
            return Vec::new();
        };
        self.presence = Some(presence.to_owned());
        self.session()
    }

    fn nullable<'de, D, T>(deserializer: D) -> Result<T, D::Error>
    where
        D: serde::Deserializer<'de>,
        T: Default + Deserialize<'de>,
    {
        Option::<T>::deserialize(deserializer).map(Option::unwrap_or_default)
    }

    fn media(url: &str, folder: &str, name: &str) -> String {
        match (url, name) {
            ("", "") => String::new(),
            ("", name) => format!("{MEDIA}/{folder}/{name}.png"),
            (url, _) if url.starts_with('/') => format!("{MEDIA}{url}"),
            (url, _) => url.to_owned(),
        }
    }

    fn timestamp(seconds: i64) -> String {
        jiff::Timestamp::from_second(seconds)
            .map(|timestamp| timestamp.to_string())
            .unwrap_or_default()
    }
}
