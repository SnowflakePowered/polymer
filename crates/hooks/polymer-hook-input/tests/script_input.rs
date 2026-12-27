use polymer_hook_input::script::{Definition, Mapping};
use polymer_protocol::input::{GamepadButton, GamepadReport};
use std::{collections::BTreeMap, path::Path};

struct Plugin;

impl Plugin {
    fn definition(name: &str) -> Mapping {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../plugins")
            .join(name)
            .join("hooks/android/input.toml");
        let document: toml::Table = std::fs::read_to_string(path).unwrap().parse().unwrap();
        Mapping::new(Definition::from_json(&serde_json::to_string(&document).unwrap()).unwrap())
    }
}

#[test]
fn duckstation_releases_opposite_half_before_pressing_and_disconnects() {
    let mut mapping = Plugin::definition("duckstation");
    let mut report = GamepadReport {
        left_stick: [i16::MAX, 0],
        ..Default::default()
    };
    let initial = mapping.update(0, Some("DUALSHOCK_CONTROLLER"), Some(&report), [0.0; 2]);
    assert_eq!(
        initial
            .iter()
            .map(|event| (event.destination.id, event.value))
            .collect::<Vec<_>>(),
        [(18, 1.0)]
    );
    report.left_stick[0] = i16::MIN;
    let reversed = mapping.update(0, Some("DUALSHOCK_CONTROLLER"), Some(&report), [0.0; 2]);
    assert_eq!(
        reversed
            .iter()
            .map(|event| (event.destination.id, event.value))
            .collect::<Vec<_>>(),
        [(18, 0.0), (17, 1.0)]
    );
    let disconnected = mapping.update(0, None, None, [0.0; 2]);
    assert_eq!(
        disconnected
            .iter()
            .map(|event| (event.destination.id, event.value))
            .collect::<Vec<_>>(),
        [(17, 0.0)]
    );
}

#[test]
fn watermelon_changes_layout_without_leaving_the_previous_control_held() {
    let mut mapping = Plugin::definition("watermelonu");
    let report = GamepadReport {
        buttons: GamepadButton::B.mask(),
        ..Default::default()
    };
    let initial = mapping.update(2, Some("WIIU_DRC_CONTROLLER"), Some(&report), [0.0; 2]);
    assert_eq!(
        initial
            .iter()
            .map(|event| (event.player, event.destination.id, event.value))
            .collect::<Vec<_>>(),
        [(2, 1, 1.0)]
    );
    let changed = mapping.update(2, Some("WII_REMOTE_CONTROLLER"), Some(&report), [0.0; 2]);
    assert_eq!(
        changed
            .iter()
            .map(|event| (event.destination.id, event.value))
            .collect::<Vec<_>>(),
        [(1, 0.0), (2, 1.0)]
    );
    assert!(
        mapping
            .update(
                0,
                Some("WII_REMOTE_CONTROLLER"),
                Some(&GamepadReport::default()),
                [0.0; 2]
            )
            .is_empty()
    );
}

#[test]
fn retroarch_n64_routes_analog_and_digital_trigger_outputs_together() {
    let mut mapping = Plugin::definition("retroarch");
    let mut report = GamepadReport {
        right_trigger: u16::MAX / 4,
        ..Default::default()
    };
    let partial = mapping.update(0, Some("N64_CONTROLLER"), Some(&report), [0.0; 2]);
    assert_eq!(partial.len(), 1);
    assert_eq!(
        (&*partial[0].destination.group, partial[0].destination.id),
        ("axis", 6)
    );
    report.right_trigger = u16::MAX;
    let pressed = mapping.update(0, Some("N64_CONTROLLER"), Some(&report), [0.0; 2]);
    assert!(
        pressed
            .iter()
            .any(|event| event.destination.group == "trigger"
                && event.destination.id == 104
                && event.value == 1.0)
    );
    assert!(
        pressed
            .iter()
            .any(|event| event.destination.group == "retropad"
                && event.destination.id == 12
                && event.value == 1.0)
    );
    report.right_trigger = u16::MAX / 4;
    let released = mapping.update(0, Some("N64_CONTROLLER"), Some(&report), [0.0; 2]);
    assert_eq!(
        released.iter().filter(|event| event.value == 0.0).count(),
        2
    );
    assert!(released.last().unwrap().value > 0.0);
}

#[test]
fn lemuroid_keeps_a_shared_destination_held_until_all_sources_release() {
    let mut mapping = Plugin::definition("lemuroid");
    let mut report = GamepadReport {
        buttons: GamepadButton::DpadUp.mask() | GamepadButton::X.mask(),
        ..Default::default()
    };
    let initial = mapping.update(0, Some("WS_LAYOUT"), Some(&report), [0.0; 2]);
    assert!(
        initial
            .iter()
            .any(|event| event.destination.id == 19 && event.value == 1.0)
    );
    report.buttons = GamepadButton::DpadUp.mask();
    assert!(
        mapping
            .update(0, Some("WS_LAYOUT"), Some(&report), [0.0; 2])
            .is_empty()
    );
    report.buttons = 0;
    let released = mapping.update(0, Some("WS_LAYOUT"), Some(&report), [0.0; 2]);
    assert_eq!(released.len(), 1);
    assert_eq!((released[0].destination.id, released[0].value), (19, 0.0));
}

#[test]
fn android_plugin_bindings_return_to_neutral_after_layout_removal() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../plugins");
    for plugin in std::fs::read_dir(root).unwrap().flatten() {
        let path = plugin.path().join("hooks/android/input.toml");
        if !path.is_file() {
            continue;
        }
        let document: toml::Table = std::fs::read_to_string(&path).unwrap().parse().unwrap();
        let definition = Definition::from_json(&serde_json::to_string(&document).unwrap())
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let mut mapping = Mapping::new(definition);
        let layouts = document
            .get("layouts")
            .and_then(toml::Value::as_table)
            .map(|layouts| layouts.keys().map(String::as_str).collect::<Vec<_>>())
            .unwrap_or_default();
        let mut delivered = BTreeMap::new();
        for layout in std::iter::once(None).chain(layouts.into_iter().map(Some)) {
            for direction in [i16::MIN, i16::MAX] {
                let report = GamepadReport {
                    buttons: (1 << GamepadButton::ALL.len()) - 1,
                    left_stick: [direction; 2],
                    right_stick: [direction; 2],
                    left_trigger: u16::MAX,
                    right_trigger: u16::MAX,
                    ..Default::default()
                };
                for event in mapping.update(0, layout, Some(&report), [1.0, -1.0]) {
                    delivered.insert(event.destination, event.value);
                }
            }
        }
        assert!(
            delivered.values().any(|value| *value != 0.0),
            "{}",
            path.display()
        );
        for event in mapping.update(0, None, None, [0.0; 2]) {
            delivered.insert(event.destination, event.value);
        }
        assert!(
            delivered.values().all(|value| *value == 0.0),
            "{}",
            path.display()
        );
    }
}
