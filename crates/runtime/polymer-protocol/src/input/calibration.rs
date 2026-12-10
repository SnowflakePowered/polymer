use super::DeviceState;
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{IgnoredAny, MapAccess, SeqAccess, Visitor},
};
use std::marker::PhantomData;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StickCalibration {
    pub center: [i16; 2],
    pub min: [i16; 2],
    pub max: [i16; 2],
    #[serde(deserialize_with = "finite")]
    pub dead_zone: f32,
    #[serde(deserialize_with = "finite")]
    pub outer_dead_zone: f32,
}

impl Default for StickCalibration {
    fn default() -> Self {
        Self {
            center: [0; 2],
            min: [i16::MIN; 2],
            max: [i16::MAX; 2],
            dead_zone: 0.0,
            outer_dead_zone: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerCalibration {
    pub min: u16,
    pub max: u16,
    #[serde(deserialize_with = "finite")]
    pub dead_zone: f32,
}

impl Default for TriggerCalibration {
    fn default() -> Self {
        Self {
            min: 0,
            max: u16::MAX,
            dead_zone: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MotionCalibration {
    pub accelerometer_bias: [f32; 3],
    pub accelerometer_scale: [f32; 3],
    pub gyroscope_bias: [f32; 3],
    pub gyroscope_scale: [f32; 3],
}

impl Default for MotionCalibration {
    fn default() -> Self {
        Self {
            accelerometer_bias: [0.0; 3],
            accelerometer_scale: [1.0; 3],
            gyroscope_bias: [0.0; 3],
            gyroscope_scale: [1.0; 3],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SensorBarPosition {
    #[default]
    Above,
    Below,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "u64", into = "u8")]
pub enum IrSensitivity {
    Level1,
    Level2,
    #[default]
    Level3,
    Level4,
    Level5,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum IrMode {
    #[default]
    Basic,
    Extended,
    Full,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PointerSetup {
    #[serde(default, deserialize_with = "Lenient::or_default")]
    pub sensor_bar: SensorBarPosition,
    #[serde(default, deserialize_with = "Lenient::or_default")]
    pub sensitivity: IrSensitivity,
    #[serde(default, deserialize_with = "Lenient::or_default")]
    pub mode: IrMode,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Calibration {
    #[serde(deserialize_with = "pair")]
    pub sticks: [Option<StickCalibration>; 2],
    #[serde(deserialize_with = "pair")]
    pub triggers: [Option<TriggerCalibration>; 2],
    pub motion: Option<MotionCalibration>,
    #[serde(deserialize_with = "pointer")]
    pub pointer: Option<PointerSetup>,
}

impl TryFrom<u64> for IrSensitivity {
    type Error = &'static str;

    fn try_from(level: u64) -> Result<Self, Self::Error> {
        match level {
            1 => Ok(Self::Level1),
            2 => Ok(Self::Level2),
            3 => Ok(Self::Level3),
            4 => Ok(Self::Level4),
            5 => Ok(Self::Level5),
            _ => Err("IR sensitivity must be from 1 to 5"),
        }
    }
}

impl From<IrSensitivity> for u8 {
    fn from(sensitivity: IrSensitivity) -> Self {
        sensitivity as u8 + 1
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Lenient<T> {
    Known(T),
    Unknown(IgnoredAny),
}

impl<T: Default> Lenient<T> {
    fn or_default<'de, D>(deserializer: D) -> Result<T, D::Error>
    where
        D: Deserializer<'de>,
        T: Deserialize<'de>,
    {
        Ok(match Self::deserialize(deserializer)? {
            Self::Known(value) => value,
            Self::Unknown(_) => T::default(),
        })
    }
}

fn finite<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
    Some(f64::deserialize(deserializer)? as f32)
        .filter(|value| value.is_finite())
        .ok_or_else(|| serde::de::Error::custom("expected a finite number"))
}

fn pointer<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<PointerSetup>, D::Error> {
    Ok(
        Option::<Lenient<PointerSetup>>::deserialize(deserializer)?.map(|pointer| match pointer {
            Lenient::Known(pointer) => pointer,
            Lenient::Unknown(_) => PointerSetup::default(),
        }),
    )
}

fn pair<'de, D, T>(deserializer: D) -> Result<[Option<T>; 2], D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    deserializer.deserialize_any(Pair(PhantomData))
}

struct Pair<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de>> Visitor<'de> for Pair<T> {
    type Value = [Option<T>; 2];

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("an array")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let Some(first) = seq.next_element::<Option<T>>()? else {
            return Ok([None, None]);
        };
        let second = seq.next_element::<Option<T>>()?.flatten();
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok([first, second])
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        Ok([None, None])
    }

    fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
        Ok([None, None])
    }

    fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
        Ok([None, None])
    }

    fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
        Ok([None, None])
    }

    fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
        Ok([None, None])
    }

    fn visit_str<E>(self, _: &str) -> Result<Self::Value, E> {
        Ok([None, None])
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok([None, None])
    }
}

impl Calibration {
    pub fn merge(&mut self, update: &Self) {
        for index in 0..2 {
            if update.sticks[index].is_some() {
                self.sticks[index] = update.sticks[index];
            }
            if update.triggers[index].is_some() {
                self.triggers[index] = update.triggers[index];
            }
        }
        if update.motion.is_some() {
            self.motion = update.motion;
        }
        if update.pointer.is_some() {
            self.pointer = update.pointer;
        }
    }

    pub fn without_shaping(&self) -> Self {
        let mut calibration = self.clone();
        for stick in calibration.sticks.iter_mut().flatten() {
            stick.dead_zone = 0.0;
            stick.outer_dead_zone = 0.0;
        }
        for trigger in calibration.triggers.iter_mut().flatten() {
            trigger.dead_zone = 0.0;
        }
        calibration
    }

    pub fn correct(&self, state: &mut DeviceState) {
        let sticks = [
            &mut state.gamepad.left_stick,
            &mut state.gamepad.right_stick,
        ];
        for (values, calibration) in sticks
            .into_iter()
            .zip(self.sticks)
            .filter_map(|(v, c)| c.map(|c| (v, c)))
        {
            for (axis, value) in values.iter_mut().enumerate() {
                let centered = i32::from(*value) - i32::from(calibration.center[axis]);
                let range = if centered < 0 {
                    i32::from(calibration.center[axis]) - i32::from(calibration.min[axis])
                } else {
                    i32::from(calibration.max[axis]) - i32::from(calibration.center[axis])
                }
                .max(1);
                *value = (centered * i32::from(i16::MAX) / range)
                    .clamp(i32::from(i16::MIN), i32::from(i16::MAX))
                    as i16;
            }
        }
        let triggers = [
            &mut state.gamepad.left_trigger,
            &mut state.gamepad.right_trigger,
        ];
        for (value, calibration) in triggers
            .into_iter()
            .zip(self.triggers)
            .filter_map(|(v, c)| c.map(|c| (v, c)))
        {
            let range = calibration.max.saturating_sub(calibration.min).max(1);
            *value = value
                .saturating_sub(calibration.min)
                .saturating_mul(u16::MAX)
                / range;
        }
        if let Some(motion) = self.motion {
            for axis in 0..3 {
                state.sensor.accelerometer[axis] = (state.sensor.accelerometer[axis]
                    - motion.accelerometer_bias[axis])
                    * motion.accelerometer_scale[axis];
                state.sensor.gyroscope[axis] = (state.sensor.gyroscope[axis]
                    - motion.gyroscope_bias[axis])
                    * motion.gyroscope_scale[axis];
            }
        }
    }

    pub fn shape(&self, state: &mut DeviceState) {
        let sticks = [
            &mut state.gamepad.left_stick,
            &mut state.gamepad.right_stick,
        ];
        for (values, calibration) in sticks
            .into_iter()
            .zip(self.sticks)
            .filter_map(|(v, c)| c.map(|c| (v, c)))
        {
            let x = f32::from(values[0]) / f32::from(i16::MAX);
            let y = f32::from(values[1]) / f32::from(i16::MAX);
            let magnitude = (x * x + y * y).sqrt();
            let outer = (1.0 - calibration.outer_dead_zone).max(calibration.dead_zone);
            if magnitude <= calibration.dead_zone {
                *values = [0; 2];
            } else {
                let shaped = ((magnitude - calibration.dead_zone)
                    / (outer - calibration.dead_zone).max(f32::EPSILON))
                .clamp(0.0, 1.0);
                let scale = shaped / magnitude.max(f32::EPSILON);
                values[0] = (x * scale * f32::from(i16::MAX)) as i16;
                values[1] = (y * scale * f32::from(i16::MAX)) as i16;
            }
        }
        let triggers = [
            &mut state.gamepad.left_trigger,
            &mut state.gamepad.right_trigger,
        ];
        for (value, calibration) in triggers
            .into_iter()
            .zip(self.triggers)
            .filter_map(|(v, c)| c.map(|c| (v, c)))
        {
            let normalized = f32::from(*value) / f32::from(u16::MAX);
            *value = if normalized <= calibration.dead_zone {
                0
            } else {
                (((normalized - calibration.dead_zone) / (1.0 - calibration.dead_zone))
                    * f32::from(u16::MAX)) as u16
            };
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum CalibrationKind {
    StickCenter,
    StickRange,
    TriggerRange,
    MotionBias,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CalibrationError {
    Cancelled,
    InsufficientSamples,
    DeviceUnavailable,
}

impl std::fmt::Display for CalibrationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{self:?}")
    }
}

impl std::error::Error for CalibrationError {}
