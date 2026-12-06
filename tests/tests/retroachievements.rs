use polymer_retroachievements::{RelayEvent, SessionObserver};

const SETS: &str = r#"{"Success":true,"GameId":1,"Title":"Sonic the Hedgehog","ConsoleId":1,
"ImageIconUrl":"https://media.retroachievements.org/Images/085573.png","RichPresenceGameId":1,
"RichPresencePatch":"","Sets":[{"AchievementSetId":1,"GameId":1,"Title":null,"Type":"core",
"ImageIconUrl":"https://media.retroachievements.org/Images/085573.png","Achievements":[
{"ID":10,"Title":"First","Description":"Do the first thing","Points":5,"Flags":3,"BadgeName":"250336",
"BadgeURL":"https://media.retroachievements.org/Badge/250336.png",
"BadgeLockedURL":"https://media.retroachievements.org/Badge/250336_lock.png"},
{"ID":11,"Title":"Second","Description":"Do the second thing","Points":10,"Flags":5,"BadgeName":"250337"}],
"Leaderboards":[]}]}"#;

fn observe(observer: &mut SessionObserver, body: &str, response: &str) -> Vec<RelayEvent> {
    observer.observe(None, body.as_bytes(), response.as_bytes())
}

#[test]
fn session_follows_rcheevos_traffic() {
    let mut observer = SessionObserver::default();
    assert!(
        observe(
            &mut observer,
            "r=achievementsets&u=user&t=token&m=abcdef",
            SETS
        )
        .is_empty()
    );

    let started = observe(
        &mut observer,
        "r=startsession&u=user&t=token&g=1&h=1&m=abcdef&l=11.0",
        r#"{"Success":true,"Unlocks":[{"ID":10,"When":1700000000}],"HardcoreUnlocks":[],"ServerNow":1700000100}"#,
    );
    assert_eq!(
        started[0],
        RelayEvent::Started {
            game_id: 1,
            hash: "abcdef".to_owned()
        }
    );
    let RelayEvent::Session(session) = &started[1] else {
        panic!("startsession publishes the session");
    };
    assert!(session.hardcore);
    assert_eq!(session.game.title, "Sonic the Hedgehog");
    assert_eq!(session.achievements.len(), 2);
    let first = &session.achievements[0];
    assert_eq!(
        first.unlocked.as_ref().map(|unlocked| unlocked.hardcore),
        Some(false)
    );
    assert_eq!(
        first.unlocked.as_ref().map(|unlocked| unlocked.at.as_str()),
        Some("2023-11-14T22:13:20Z")
    );
    let second = &session.achievements[1];
    assert!(second.unofficial);
    assert_eq!(
        second.badge_locked_url,
        "https://media.retroachievements.org/Badge/250337_lock.png"
    );

    let awarded = observe(
        &mut observer,
        "r=awardachievement&u=user&t=token&a=11&h=1&m=abcdef&o=30&v=x",
        r#"{"Success":true,"Score":120,"SoftcoreScore":4,"AchievementID":11,"AchievementsRemaining":0}"#,
    );
    let RelayEvent::Unlock(unlock) = &awarded[0] else {
        panic!("an accepted award publishes an unlock");
    };
    assert_eq!(unlock.achievement.id, 11);
    assert!(unlock.hardcore && unlock.delayed);
    assert_eq!(unlock.remaining, Some(0));
    let RelayEvent::Session(session) = &awarded[1] else {
        panic!("an accepted award republishes the session");
    };
    assert_eq!(
        session.score.map(|score| (score.hardcore, score.softcore)),
        Some((120, 4))
    );

    let rejected = observe(
        &mut observer,
        "r=awardachievement&u=user&t=token&a=10&h=1",
        r#"{"Success":false,"Error":"User already has this achievement unlocked in hardcore mode."}"#,
    );
    assert!(rejected.is_empty());

    let pinged = observe(
        &mut observer,
        "r=ping&u=user&t=token&g=1&m=Green+Hill+Zone",
        r#"{"Success":true}"#,
    );
    let RelayEvent::Session(session) = &pinged[0] else {
        panic!("new rich presence republishes the session");
    };
    assert_eq!(session.presence.as_deref(), Some("Green Hill Zone"));
    assert!(
        observe(
            &mut observer,
            "r=ping&u=user&t=token&g=1&m=Green+Hill+Zone",
            r#"{"Success":true}"#
        )
        .is_empty()
    );
}
