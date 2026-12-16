use polymer_protocol::{BatteryStatus, NetworkKind, NetworkStatus};
use std::sync::OnceLock;
use windows::{
    Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation},
    Win32::System::{
        Com::CoIncrementMTAUsage,
        Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
    },
};

const BATTERY_CHARGING: u8 = 8;
const BATTERY_ABSENT: u8 = 128;
const BATTERY_UNKNOWN: u8 = 255;
const SIGNAL_BARS: f32 = 5.0;

/// Battery and network state of this machine.
pub struct SystemStatus;

impl SystemStatus {
    pub fn battery() -> Option<BatteryStatus> {
        let mut status = SYSTEM_POWER_STATUS::default();
        unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
        if status.BatteryFlag & BATTERY_ABSENT != 0 || status.BatteryFlag == BATTERY_UNKNOWN {
            return None;
        }
        Some(BatteryStatus {
            level: (status.BatteryLifePercent <= 100)
                .then(|| f32::from(status.BatteryLifePercent) / 100.0),
            charging: status.BatteryFlag & BATTERY_CHARGING != 0,
            plugged_in: status.ACLineStatus == 1,
        })
    }

    pub fn network() -> Option<NetworkStatus> {
        static APARTMENT: OnceLock<bool> = OnceLock::new();
        if !*APARTMENT.get_or_init(|| unsafe { CoIncrementMTAUsage() }.is_ok()) {
            return None;
        }
        let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() else {
            return Some(NetworkStatus {
                connected: false,
                internet: false,
                kind: None,
                strength: None,
            });
        };
        let level = profile.GetNetworkConnectivityLevel().ok()?;
        let wifi = profile.IsWlanConnectionProfile().unwrap_or(false);
        let cellular = profile.IsWwanConnectionProfile().unwrap_or(false);
        let ethernet = profile
            .NetworkAdapter()
            .and_then(|adapter| adapter.IanaInterfaceType())
            .is_ok_and(|kind| kind == 6);
        let kind = match (wifi, cellular, ethernet) {
            (true, _, _) => NetworkKind::Wifi,
            (_, true, _) => NetworkKind::Cellular,
            (_, _, true) => NetworkKind::Ethernet,
            _ => NetworkKind::Other,
        };
        let strength = (wifi || cellular)
            .then(|| profile.GetSignalBars().and_then(|bars| bars.Value()).ok())
            .flatten()
            .map(|bars| f32::from(bars) / SIGNAL_BARS);
        Some(NetworkStatus {
            connected: level != NetworkConnectivityLevel::None,
            internet: level == NetworkConnectivityLevel::InternetAccess,
            kind: Some(kind),
            strength,
        })
    }
}
