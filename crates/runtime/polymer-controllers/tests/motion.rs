use polymer_config::input::{ControllerBindings, Orientation, ProjectionMode};
use polymer_controllers::{layout::InputLayout, mapping::Mapping};
use polymer_protocol::input::SensorReport;

const SAMPLE: SensorReport = SensorReport {
    accelerometer: [1.0, 9.0, -3.0],
    gyroscope: [0.5, -0.25, 2.0],
    orientation: [0.0; 4],
    has_orientation: false,
    sampled_at_ns: 7,
};

fn bindings(overrides: &[(&str, &str)]) -> ControllerBindings {
    ControllerBindings::try_from_strings(
        overrides
            .iter()
            .map(|(target, source)| ((*target).to_owned(), (*source).to_owned())),
    )
    .expect("bindings parse")
}

fn apply(layout: &str, mode: ProjectionMode, overrides: &[(&str, &str)]) -> SensorReport {
    let layout = InputLayout::get(layout).expect("layout exists");
    let bindings = bindings(overrides);
    layout
        .validate_controller_bindings(&bindings)
        .expect("bindings validate");
    Mapping::compile(layout, mode, Orientation::Vertical, &bindings)
        .expect("mapping compiles")
        .apply_motion(SAMPLE)
}

#[test]
fn motion_reaches_every_layout_unless_it_is_mapped_away() {
    for layout in InputLayout::all() {
        for mode in [ProjectionMode::Name, ProjectionMode::Position] {
            assert_eq!(apply(&layout.id, mode, &[]), SAMPLE, "{}", layout.id);
        }
    }
}

#[test]
fn a_custom_mapping_keeps_motion_it_does_not_mention() {
    assert_eq!(apply("GB_LAYOUT", ProjectionMode::Custom, &[]), SAMPLE);
}

#[test]
fn turning_off_one_direction_leaves_the_opposite_one() {
    let forward = ("analog.accelerometer.y+", "none");
    let backward = ("analog.accelerometer.y-", "none");
    let without = |target| apply("GB_LAYOUT", ProjectionMode::Name, &[target]);
    assert_eq!(without(forward).accelerometer, [1.0, 9.0, 0.0]);
    assert_eq!(without(backward).accelerometer, SAMPLE.accelerometer);
}

#[test]
fn swapped_directions_mirror_an_axis() {
    let swapped = apply(
        "GBA_LAYOUT",
        ProjectionMode::Name,
        &[
            ("analog.gyroscope.z+", "analog.gyroscope.z-"),
            ("analog.gyroscope.z-", "analog.gyroscope.z+"),
        ],
    );
    assert_eq!(swapped.gyroscope, [0.5, 0.25, 2.0]);
    assert_eq!(swapped.accelerometer, SAMPLE.accelerometer);
}

#[test]
fn only_motion_of_the_same_kind_drives_motion() {
    let layout = InputLayout::get("GBA_LAYOUT").expect("layout exists");
    for (target, source) in [
        ("analog.accelerometer.x+", "analog.gyroscope.x+"),
        ("analog.accelerometer.x+", "analog.stick.left.x+"),
        ("analog.accelerometer.x+", "mouse.delta.x"),
        ("analog.accelerometer.x+", "key.KeyA"),
        ("button.a", "analog.accelerometer.x+"),
    ] {
        assert!(
            layout
                .validate_controller_bindings(&bindings(&[(target, source)]))
                .is_err(),
            "{source} should not bind {target}"
        );
    }
}
