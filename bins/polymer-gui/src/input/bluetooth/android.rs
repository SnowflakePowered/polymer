pub(super) struct BluetoothUi;

impl BluetoothUi {
    pub(super) fn set_session_active(&mut self, _active: bool) {}

    pub(super) fn connect(&mut self, _id: &str) -> Result<(), String> {
        Err("Bluetooth controllers are not available on Android".to_owned())
    }

    pub(super) fn forget(&mut self, _id: &str) -> Result<(), String> {
        Err("Bluetooth controllers are not available on Android".to_owned())
    }

    pub(super) fn disconnect(&mut self, _id: &str) {}

    pub(super) fn merge(&mut self, controllers: &mut serde_json::Value) {
        controllers["availability"]["ble"] = "unavailable".into();
        controllers["availability"]["edr"] = "unavailable".into();
    }
}
