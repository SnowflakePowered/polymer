use std::sync::Arc;

use async_trait::async_trait;
use dashmap::DashMap;
use tokio::sync::broadcast;

use crate::{
    DeviceAddr, Error, Result,
    transport::bredr::hci::{Command, Event, HciHost, Opcode},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LinkKey {
    pub value: [u8; 16],
    pub key_type: u8,
}

#[async_trait]
pub trait LinkKeyStore: Send + Sync {
    async fn get(&self, addr: DeviceAddr) -> Result<Option<LinkKey>>;
    async fn put(&self, addr: DeviceAddr, key: LinkKey) -> Result<()>;
    async fn remove(&self, addr: DeviceAddr) -> Result<()>;
}

#[derive(Clone, Debug)]
pub enum PinCode {
    /// Adapter address, in the raw reversed order expected by a Wii Remote
    /// bonded using its red SYNC button.
    LocalAddress,
    /// Wii Remote address, in reversed order, for temporary 1+2 pairing.
    RemoteAddress,
    Fixed(Vec<u8>),
}

impl PinCode {
    pub fn for_policy(policy: crate::devices::PairingPolicy) -> Option<Self> {
        use crate::devices::PairingPolicy;
        match policy {
            PairingPolicy::FixedPin(pin) => Some(Self::Fixed(pin.to_vec())),
            PairingPolicy::RemoteAddressPin => Some(Self::RemoteAddress),
            PairingPolicy::LocalAddressPin => Some(Self::LocalAddress),
            PairingPolicy::SecureSimplePairing | PairingPolicy::PseudoOob => None,
        }
    }

    pub(crate) fn resolve(&self, local: DeviceAddr, remote: DeviceAddr) -> Option<Vec<u8>> {
        let pin = match self {
            Self::LocalAddress => local.hci_bytes().to_vec(),
            Self::RemoteAddress => remote.hci_bytes().to_vec(),
            Self::Fixed(value) => value.clone(),
        };
        (pin.len() <= 16).then_some(pin)
    }
}

pub struct PairingAgent {
    host: Arc<HciHost>,
    keys: Arc<dyn LinkKeyStore>,
    pins: DashMap<DeviceAddr, PinCode>,
}

impl PairingAgent {
    pub fn new(host: Arc<HciHost>, keys: Arc<dyn LinkKeyStore>) -> Self {
        Self {
            host,
            keys,
            pins: DashMap::new(),
        }
    }

    pub fn set_pin(&self, addr: DeviceAddr, pin: PinCode) -> Result<()> {
        self.pins.insert(addr, pin);
        Ok(())
    }

    pub fn clear_pin(&self, addr: DeviceAddr) -> Result<()> {
        self.pins.remove(&addr);
        Ok(())
    }

    pub async fn forget(&self, addr: DeviceAddr) -> Result<()> {
        self.clear_pin(addr)?;
        self.keys.remove(addr).await
    }

    pub async fn run(self: Arc<Self>) -> Result<()> {
        let mut events = self.host.events();
        loop {
            match events.recv().await {
                Ok(event) => {
                    if let Err(error) = self.handle(event).await {
                        tracing::warn!(%error, "BR/EDR pairing event failed");
                    }
                }
                Err(broadcast::error::RecvError::Lagged(count)) => {
                    tracing::warn!(count, "BR/EDR pairing agent dropped HCI events");
                }
                Err(broadcast::error::RecvError::Closed) => return Err(Error::ChannelClosed),
            }
        }
    }

    pub async fn handle(&self, event: Event) -> Result<()> {
        match event {
            Event::LinkKeyRequest { addr } => {
                let command = match self.keys.get(addr).await? {
                    Some(key) => Command::link_key_reply(addr, key.value),
                    None => Command::address_only(Opcode::LINK_KEY_REQUEST_NEGATIVE_REPLY, addr),
                };
                self.host
                    .execute_checked(command, "Link Key Request Reply")
                    .await?;
            }
            Event::LinkKeyNotification {
                addr,
                key,
                key_type,
            } => {
                self.keys
                    .put(
                        addr,
                        LinkKey {
                            value: key,
                            key_type,
                        },
                    )
                    .await?
            }
            Event::PinCodeRequest { addr } => {
                let pin = self.pins.get(&addr).map(|pin| pin.clone());
                let command = pin
                    .and_then(|pin| pin.resolve(self.host.info().address, addr))
                    .and_then(|pin| Command::pin_reply(addr, &pin))
                    .unwrap_or_else(|| {
                        Command::address_only(Opcode::PIN_CODE_REQUEST_NEGATIVE_REPLY, addr)
                    });
                self.host
                    .execute_checked(command, "PIN Code Request Reply")
                    .await?;
            }
            Event::IoCapabilityRequest { addr } => {
                self.host
                    .execute_checked(
                        Command::io_capability_reply(addr),
                        "IO Capability Request Reply",
                    )
                    .await?;
            }
            Event::UserConfirmationRequest { addr, .. } => {
                self.host
                    .execute_checked(
                        Command::address_only(Opcode::USER_CONFIRMATION_REQUEST_REPLY, addr),
                        "User Confirmation Request Reply",
                    )
                    .await?;
            }
            _ => {}
        }
        Ok(())
    }
}
