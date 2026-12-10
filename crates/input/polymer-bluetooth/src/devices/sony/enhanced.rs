use crate::{
    DisconnectReceiver, Error, ReportReceiver, Result, Transport,
    devices::{
        ConnectOptions, ConnectionPolicy, ControllerDevice, ControllerSession, DeviceIdentity,
        InboundHidMode, MatchConfidence, ProfileId, ReconnectPolicy, SensorCalibration,
    },
};
use async_trait::async_trait;
use std::{sync::Arc, time::Duration};

use super::motion::{FactoryCalibration, GyroLayout};
use super::{dualsense, dualshock4};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SonyEnhancedDevice {
    DualShock4,
    DualSense,
}

impl SonyEnhancedDevice {
    fn name(self) -> &'static str {
        match self {
            Self::DualShock4 => "DualShock4",
            Self::DualSense => "DualSense",
        }
    }

    fn disconnected_error(self) -> Error {
        Error::InvalidPacket(match self {
            Self::DualShock4 => "DualShock4 disconnected during synchronization",
            Self::DualSense => "DualSense disconnected during synchronization",
        })
    }

    fn enhanced_input_ready(self, data: &[u8]) -> bool {
        match self {
            Self::DualShock4 => dualshock4::protocol::InputReport::parse(data).is_some(),
            // SDL waits until the 3.4s startup animation has finished;
            // the device timestamp counts in one-third microseconds.
            Self::DualSense => dualsense::protocol::InputReport::parse(data)
                .is_some_and(|report| report.timestamp.get() >= 10_200_000),
        }
    }

    fn output_report(self, output: &Output, reset_leds: bool) -> [u8; 78] {
        match self {
            Self::DualShock4 => dualshock4::protocol::Output {
                player: output.player,
                low: output.low,
                high: output.high,
            }
            .report(),
            Self::DualSense => dualsense::protocol::Output {
                player: output.player,
                low: output.low,
                high: output.high,
                sequence: output.sequence,
            }
            .report(reset_leds),
        }
    }
}

#[async_trait]
impl ControllerDevice for SonyEnhancedDevice {
    fn id(&self) -> ProfileId {
        ProfileId::new(match self {
            Self::DualShock4 => "sony.dualshock4",
            Self::DualSense => "sony.dualsense",
        })
    }
    fn display_name(&self) -> &'static str {
        match self {
            Self::DualShock4 => "DualShock 4",
            Self::DualSense => "DualSense",
        }
    }
    fn matches(&self, identity: &DeviceIdentity) -> Option<MatchConfidence> {
        // 0x0ba0 is Sony's USB wireless adapter, not a BR/EDR controller.
        let products: &[u16] = match self {
            Self::DualShock4 => &[0x05c4, 0x09cc],
            Self::DualSense => &[0x0ce6, 0x0df2],
        };
        identity
            .has_pnp(super::SONY_VENDOR_ID, products)
            .then_some(MatchConfidence::Pnp)
    }
    fn serial(&self, identity: &DeviceIdentity) -> Option<Arc<str>> {
        Some(Arc::from(identity.address.to_string()))
    }
    fn connection_policy(&self, _: &DeviceIdentity, _: &ConnectOptions) -> ConnectionPolicy {
        ConnectionPolicy {
            reconnect: ReconnectPolicy::ControllerInitiated,
            inbound_hid: InboundHidMode::HostAuthAndOpen,
            ..ConnectionPolicy::default()
        }
    }
    fn preferred_input_report_id(&self) -> Option<u8> {
        Some(match self {
            Self::DualShock4 => 0x11,
            Self::DualSense => 0x31,
        })
    }
    fn connect(&self, options: &ConnectOptions) -> Box<dyn ControllerSession> {
        Box::new(Session {
            device: *self,
            calibration: None,
            output: Output {
                player: options.player_index,
                ..Default::default()
            },
        })
    }
}

#[derive(Clone, Default)]
struct Output {
    player: u8,
    low: u16,
    high: u16,
    sequence: u8,
}

struct Session {
    device: SonyEnhancedDevice,
    calibration: Option<SensorCalibration>,
    output: Output,
}

impl Session {
    async fn write(
        &mut self,
        transport: &mut dyn Transport,
        mut next: Output,
        reset_leds: bool,
    ) -> Result<()> {
        next.sequence = self.output.sequence;
        transport
            .send(&self.device.output_report(&next, reset_leds))
            .await?;
        next.sequence = (next.sequence + 1) & 15;
        self.output = next;
        Ok(())
    }

    async fn wait_for_enhanced_input(
        &self,
        reports: &mut ReportReceiver,
        disconnections: &mut Option<DisconnectReceiver>,
    ) -> Result<()> {
        loop {
            let received = tokio::select! {
                report = reports.recv() => report,
                _ = async {
                    match disconnections.as_mut() {
                        Some(receiver) => { let _ = receiver.recv().await; }
                        None => std::future::pending::<()>().await,
                    }
                } => return Err(self.device.disconnected_error()),
            };
            match received {
                Ok(data) if self.device.enhanced_input_ready(&data) => return Ok(()),
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => return Err(self.device.disconnected_error()),
            }
        }
    }
}

#[async_trait]
impl ControllerSession for Session {
    fn sensor_calibration(&self) -> Option<SensorCalibration> {
        self.calibration
    }
    async fn synchronize(&mut self, transport: &mut dyn Transport) -> Result<()> {
        // Subscribe before the first output: it enables enhanced Bluetooth input.
        let mut reports = transport.reports();
        let mut disconnections = transport.disconnections();
        self.write(transport, self.output.clone(), false).await?;
        let timeout = match self.device {
            SonyEnhancedDevice::DualShock4 => "DualShock4 enhanced input",
            SonyEnhancedDevice::DualSense => "DualSense enhanced input/startup animation",
        };
        tokio::time::timeout(
            Duration::from_secs(6),
            self.wait_for_enhanced_input(&mut reports, &mut disconnections),
        )
        .await
        .map_err(|_| Error::Timeout(timeout))??;
        let name = self.device.name();
        let layout = match self.device {
            SonyEnhancedDevice::DualShock4 => GyroLayout::Split,
            SonyEnhancedDevice::DualSense => GyroLayout::Interleaved,
        };
        // Motion is usable without factory data, so a failed calibration read
        // must not undo an otherwise healthy controller connection.
        self.calibration = match transport
            .get_report(crate::transport::HidReportType::Feature, 5, 41)
            .await
        {
            Ok(data) => FactoryCalibration::parse(&data, layout),
            Err(error) => {
                tracing::warn!(%error, "{name} factory calibration read failed");
                None
            }
        };
        if self.calibration.is_none() {
            tracing::warn!(
                "{name} using nominal motion scales; factory calibration unavailable or invalid"
            );
        }
        if self.device == SonyEnhancedDevice::DualSense {
            self.write(transport, self.output.clone(), true).await?;
            self.write(transport, self.output.clone(), false).await?;
        }
        Ok(())
    }
    async fn set_player_led(&mut self, transport: &mut dyn Transport, slot: u8) -> Result<()> {
        let mut next = self.output.clone();
        next.player = slot;
        self.write(transport, next, false).await
    }
    async fn set_rumble(
        &mut self,
        transport: &mut dyn Transport,
        low: u16,
        high: u16,
    ) -> Result<()> {
        let mut next = self.output.clone();
        next.low = low;
        next.high = high;
        self.write(transport, next, false).await
    }
}
