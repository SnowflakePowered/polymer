//! Host Controller Interface support.

pub mod command;
mod controller;
mod credits;
mod dispatch;
mod event;
mod host;
mod packet;
pub mod trace;
#[cfg(not(target_os = "linux"))]
mod usb;
#[cfg(target_os = "linux")]
mod user_channel;

#[cfg(not(target_os = "linux"))]
use usb as transport;
#[cfg(target_os = "linux")]
use user_channel as transport;

pub use controller::{HciController, LeController};
pub use credits::AclCredits;
pub use event::{ConnectionLinkType, Event, InquiryResult};
pub use host::{ControllerInfo, HciHost, L2capFrame, L2capFrames};
pub use packet::{AclPacket, AclReassembler, BoundaryFlag};
pub use transport::{AdapterInfo, AdapterSelector};
#[cfg(not(target_os = "linux"))]
pub use usb::UsbHci as HciTransport;
#[cfg(target_os = "linux")]
pub use user_channel::UserChannelHci as HciTransport;
