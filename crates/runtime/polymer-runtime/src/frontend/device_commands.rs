use polymer_input::{
    Calibration, CalibrationCapture, CalibrationKind, DeviceId, Feedback, InputHub, ListenerHandle,
    PlayerIndex,
};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(super) enum ControllerDeviceCommand {
    Rumble {
        index: u8,
        low_frequency: u16,
        high_frequency: u16,
        duration_ms: u32,
    },
    Recenter {
        index: u8,
    },
    GetCalibration {
        device_id: String,
    },
    Calibrate {
        device_id: String,
        calibration: Value,
    },
    ResetCalibration {
        device_id: String,
    },
    BeginCalibration {
        device_id: String,
        kind: CalibrationKind,
    },
    CalibrationProgress {
        device_id: String,
    },
    FinishCalibration {
        device_id: String,
    },
    CancelCalibration {
        device_id: String,
    },
}

pub(super) struct DeviceCommandContext<'a> {
    pub(super) hub: &'a InputHub,
    pub(super) listener: &'a ListenerHandle,
    pub(super) captures: &'a dashmap::DashMap<DeviceId, CalibrationCapture>,
}

impl ControllerDeviceCommand {
    pub(super) fn execute(self, context: &DeviceCommandContext<'_>) -> Result<Value, String> {
        match self {
            Self::Rumble {
                index,
                low_frequency,
                high_frequency,
                duration_ms,
            } => context.feedback(
                index,
                Feedback::Rumble {
                    low_frequency,
                    high_frequency,
                    duration_ms,
                },
            ),
            Self::Recenter { index } => context.feedback(index, Feedback::Recenter),
            Self::GetCalibration { device_id } => {
                Ok(context.calibration(&context.device(&device_id)?))
            }
            Self::Calibrate {
                device_id,
                calibration,
            } => context.calibrate(&device_id, calibration),
            Self::ResetCalibration { device_id } => {
                let device = context.device(&device_id)?;
                context
                    .hub
                    .reset_calibration(&device)
                    .map_err(|error| error.to_string())?;
                Ok(context.calibration(&device))
            }
            Self::BeginCalibration { device_id, kind } => context.begin(&device_id, kind),
            Self::CalibrationProgress { device_id } => context.progress(&device_id),
            Self::FinishCalibration { device_id } => context.finish(&device_id),
            Self::CancelCalibration { device_id } => {
                if let Some((_, capture)) = context.captures.remove(&context.device(&device_id)?) {
                    capture.cancel();
                }
                Ok(Value::Null)
            }
        }
    }
}

impl DeviceCommandContext<'_> {
    fn feedback(&self, index: u8, feedback: Feedback) -> Result<Value, String> {
        self.listener
            .feedback(PlayerIndex::new(index), feedback)
            .map_err(|error| error.to_string())?;
        Ok(Value::Null)
    }

    fn device(&self, id: &str) -> Result<DeviceId, String> {
        self.hub
            .devices()
            .into_iter()
            .map(|(_, device)| device.id)
            .find(|device| device.as_str() == id)
            .ok_or_else(|| format!("unknown input device {id}"))
    }

    fn calibration(&self, device: &DeviceId) -> Value {
        serde_json::to_value(self.hub.calibration(device)).expect("calibrations are JSON values")
    }

    fn calibrate(&self, device_id: &str, calibration: Value) -> Result<Value, String> {
        let device = self.device(device_id)?;
        let calibration = if calibration.is_object() {
            serde_json::from_value(calibration).map_err(|error| error.to_string())?
        } else {
            Calibration::default()
        };
        self.hub
            .calibrate(&device, &calibration)
            .map_err(|error| error.to_string())?;
        Ok(self.calibration(&device))
    }

    fn begin(&self, device_id: &str, kind: CalibrationKind) -> Result<Value, String> {
        let device = self.device(device_id)?;
        let capture = self
            .hub
            .begin_calibration(&device, kind)
            .map_err(|error| error.to_string())?;
        self.captures.insert(device, capture);
        Ok(serde_json::json!({ "progress": 0.0 }))
    }

    fn progress(&self, device_id: &str) -> Result<Value, String> {
        let device = self.device(device_id)?;
        let progress = self
            .captures
            .get(&device)
            .map_or(0.0, |capture| capture.progress());
        Ok(serde_json::json!({ "progress": progress }))
    }

    fn finish(&self, device_id: &str) -> Result<Value, String> {
        let device = self.device(device_id)?;
        let (_, capture) = self
            .captures
            .remove(&device)
            .ok_or_else(|| "calibration capture is not active".to_owned())?;
        capture.finish().map_err(|error| error.to_string())?;
        Ok(self.calibration(&device))
    }
}
