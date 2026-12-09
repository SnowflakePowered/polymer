/// The machine's battery, when it has one.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatteryStatus {
    /// Remaining charge from 0 to 1, when the system reports it.
    pub level: Option<f32>,
    pub charging: bool,
    pub plugged_in: bool,
}

/// How the machine reaches its network.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NetworkKind {
    Wifi,
    Ethernet,
    Cellular,
    Other,
}

/// The machine's network connection.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkStatus {
    pub connected: bool,
    pub internet: bool,
    pub kind: Option<NetworkKind>,
    /// Wireless signal strength from 0 to 1.
    pub strength: Option<f32>,
}
