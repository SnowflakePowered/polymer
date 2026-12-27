use consolespec::input::{BindingKey, Component, Sign};
use polymer_config::input::projection::{Projection, Target};
use polymer_controllers::model::Control;
use polymer_protocol::input::GamepadReport;
use std::str::FromStr;

#[derive(Clone, PartialEq)]
pub(super) struct Source {
    control: Control,
    sign: f32,
}

impl Source {
    pub(super) fn compile(name: &str, layout: Option<&str>) -> Result<Self, String> {
        let key = BindingKey::from_str(name).map_err(|error| error.to_string())?;
        let key = match layout {
            Some(layout) => match Projection::shared().target(layout, key) {
                Some(Target::Key(key)) => key,
                _ => return Err(format!("hook input cannot project {layout}.{name}")),
            },
            None => key,
        };
        let control = Control::from_key(key)
            .filter(|control| !matches!(control, Control::Sensor(_)))
            .ok_or_else(|| format!("unsupported hook input source {name}"))?;
        let negative = matches!(
            key,
            BindingKey::Analog {
                component: Component {
                    sign: Sign::Negative,
                    ..
                },
                ..
            } | BindingKey::Pointer {
                component: Some(Component {
                    sign: Sign::Negative,
                    ..
                }),
                ..
            }
        );
        Ok(Self {
            control,
            sign: if negative { -1.0 } else { 1.0 },
        })
    }

    pub(super) fn read(&self, report: &GamepadReport, pointer: [f32; 2]) -> f32 {
        let value = match self.control {
            Control::Button(index) => f32::from(u8::from(report.buttons & (1 << index) != 0)),
            Control::Axis(index) => {
                let sticks = [
                    report.left_stick[0],
                    report.left_stick[1],
                    report.right_stick[0],
                    report.right_stick[1],
                ];
                match index {
                    0..=3 => (f32::from(sticks[usize::from(index)]) / f32::from(i16::MAX))
                        .clamp(-1.0, 1.0),
                    4 => f32::from(report.left_trigger) / f32::from(u16::MAX),
                    5 => f32::from(report.right_trigger) / f32::from(u16::MAX),
                    6..=7 => pointer[usize::from(index - 6)].clamp(-1.0, 1.0),
                    _ => 0.0,
                }
            }
            Control::Sensor(_) => 0.0,
        };
        value * self.sign
    }
}
