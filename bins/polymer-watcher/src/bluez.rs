use std::{
    io, thread,
    time::{Duration, Instant},
};

use zbus::{
    blocking::{
        Connection,
        fdo::{ObjectManagerProxy, PropertiesProxy},
    },
    names::InterfaceName,
    zvariant::{OwnedObjectPath, Value},
};

use crate::{lifecycle::LifecycleAdjustment, watcher::Arguments};

const SERVICE: &str = "org.bluez";
const ADAPTER_INTERFACE: &str = "org.bluez.Adapter1";
const RESTORE_TIMEOUT: Duration = Duration::from_secs(30);
const RESTORE_INTERVAL: Duration = Duration::from_millis(250);

pub struct BluezAdapter {
    connection: Connection,
    address: String,
}

impl BluezAdapter {
    fn connect(arguments: &Arguments) -> io::Result<Option<Self>> {
        let Some(address) = arguments.bluetooth_adapter.clone() else {
            return Ok(None);
        };
        Ok(Some(Self {
            connection: Connection::system().map_err(io::Error::other)?,
            address,
        }))
    }

    fn find(&self) -> io::Result<Option<(OwnedObjectPath, bool)>> {
        let objects = ObjectManagerProxy::builder(&self.connection)
            .destination(SERVICE)
            .and_then(|builder| builder.path("/"))
            .and_then(|builder| builder.build())
            .map_err(io::Error::other)?
            .get_managed_objects()
            .map_err(io::Error::other)?;
        Ok(objects.into_iter().find_map(|(path, interfaces)| {
            let (_, adapter) = interfaces
                .into_iter()
                .find(|(name, _)| name.as_str() == ADAPTER_INTERFACE)?;
            let address = adapter.get("Address")?.downcast_ref::<&str>().ok()?;
            let powered = adapter.get("Powered")?.downcast_ref::<bool>().ok()?;
            address
                .eq_ignore_ascii_case(&self.address)
                .then_some((path, powered))
        }))
    }

    fn set_powered(&self, path: &OwnedObjectPath, powered: bool) -> io::Result<()> {
        PropertiesProxy::builder(&self.connection)
            .destination(SERVICE)
            .and_then(|builder| builder.path(path.as_ref()))
            .and_then(|builder| builder.build())
            .map_err(io::Error::other)?
            .set(
                InterfaceName::from_static_str_unchecked(ADAPTER_INTERFACE),
                "Powered",
                Value::from(powered),
            )
            .map_err(io::Error::other)
    }
}

impl LifecycleAdjustment for BluezAdapter {
    fn applicable(arguments: &Arguments) -> io::Result<bool> {
        let Some(adapter) = Self::connect(arguments)? else {
            return Ok(false);
        };
        Ok(adapter.find()?.is_some_and(|(_, powered)| powered))
    }

    fn disable(arguments: &Arguments) -> io::Result<Self> {
        let adapter = Self::connect(arguments)?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "no Bluetooth adapter was given",
            )
        })?;
        if let Some((path, true)) = adapter.find()? {
            adapter.set_powered(&path, false)?;
        }
        Ok(adapter)
    }

    fn restore(&mut self) -> io::Result<()> {
        let deadline = Instant::now() + RESTORE_TIMEOUT;
        loop {
            if let Some((path, powered)) = self.find()?
                && (powered || self.set_powered(&path, true).is_ok())
            {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("BlueZ did not take back Bluetooth adapter {}", self.address),
                ));
            }
            thread::sleep(RESTORE_INTERVAL);
        }
    }
}
