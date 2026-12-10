use std::{collections::VecDeque, sync::Arc};

use dashmap::DashMap;
use tokio::sync::{broadcast, mpsc, oneshot};

use crate::{DeviceAddr, Error, Result};

use super::{
    AclCredits, AclPacket, AclReassembler, Event, L2capFrame,
    usb::{AclReceiver, AclSender, EventReceiver},
};

pub(super) type AclLinks = Arc<DashMap<u16, (u64, DeviceAddr)>>;

pub(super) enum AclWorkerMessage {
    Send {
        packet: AclPacket,
        completion: oneshot::Sender<Result<()>>,
    },
    Completed(Vec<(u16, u16)>),
    Forget(u16),
    SetCapacity(u16),
}

struct QueuedAcl {
    packet: AclPacket,
    completion: oneshot::Sender<Result<()>>,
}

pub(super) struct HciDispatcher {
    pub events: broadcast::Sender<Event>,
    pub l2cap_frames: broadcast::Sender<L2capFrame>,
    pub l2cap_signals: broadcast::Sender<L2capFrame>,
    pub acl_worker: mpsc::Sender<AclWorkerMessage>,
    pub links: AclLinks,
    pub reassembler: AclReassembler,
    pub next_link: u64,
}

impl HciDispatcher {
    pub async fn run(mut self, mut event_rx: EventReceiver, mut acl_rx: AclReceiver) {
        loop {
            tokio::select! {
                result = event_rx.receive() => match result {
                    Ok(event) => if !self.dispatch_event(event).await { break; },
                    Err(error) => { tracing::error!(%error, "Bluetooth HCI event receiver stopped"); break; }
                },
                result = acl_rx.receive() => match result {
                    Ok(packet) => self.dispatch_acl(packet),
                    Err(error) => { tracing::error!(%error, "Bluetooth ACL receiver stopped"); break; }
                },
            }
        }
    }

    async fn dispatch_event(&mut self, event: Event) -> bool {
        if let Event::NumberOfCompletedPackets(completed) = &event
            && self
                .acl_worker
                .send(AclWorkerMessage::Completed(completed.clone()))
                .await
                .is_err()
        {
            return false;
        }
        match &event {
            Event::ConnectionComplete {
                status: 0,
                handle,
                addr,
                ..
            } => {
                self.next_link += 1;
                self.links.insert(*handle, (self.next_link, *addr));
            }
            Event::DisconnectionComplete { status, handle, .. } => {
                if *status == 0 {
                    self.links.remove(handle);
                    let _ = self
                        .acl_worker
                        .send(AclWorkerMessage::Forget(*handle))
                        .await;
                }
                self.reassembler.discard_handle(*handle);
            }
            _ => {}
        }
        tracing::trace!(?event, "HCI event");
        let _ = self.events.send(event);
        true
    }

    fn dispatch_acl(&mut self, packet: AclPacket) {
        let handle = packet.handle;
        match self.reassembler.push(packet) {
            Ok(Some(pdu)) => {
                let stream = if pdu.get(2..4) == Some(&[0x01, 0x00]) {
                    &self.l2cap_signals
                } else {
                    &self.l2cap_frames
                };
                let _ = stream.send(L2capFrame { handle, pdu });
            }
            Ok(None) => {}
            Err(error) => tracing::warn!(handle, %error, "dropping malformed ACL packet"),
        }
    }
}

pub(super) struct AclWorker {
    usb: AclSender,
    credits: AclCredits,
    queue: VecDeque<QueuedAcl>,
    links: AclLinks,
}

impl AclWorker {
    pub fn new(usb: AclSender, initial_capacity: u16, links: AclLinks) -> Self {
        Self {
            usb,
            credits: AclCredits::new(initial_capacity),
            queue: VecDeque::new(),
            links,
        }
    }

    pub async fn run(mut self, mut messages: mpsc::Receiver<AclWorkerMessage>) {
        while let Some(message) = messages.recv().await {
            self.handle(message);
            self.drain().await;
        }
        for queued in self.queue {
            let _ = queued.completion.send(Err(Error::ChannelClosed));
        }
    }

    fn handle(&mut self, message: AclWorkerMessage) {
        match message {
            AclWorkerMessage::Send { packet, completion } => {
                self.queue.push_back(QueuedAcl { packet, completion })
            }
            AclWorkerMessage::Completed(entries) => {
                for (handle, count) in entries {
                    self.credits.complete(handle, count);
                }
            }
            AclWorkerMessage::Forget(handle) => {
                self.credits.forget_handle(handle);
            }
            AclWorkerMessage::SetCapacity(capacity) => self.credits.set_capacity(capacity),
        }
    }

    async fn drain(&mut self) {
        while self.credits.available() != 0 {
            let Some(queued) = self.queue.pop_front() else {
                break;
            };
            if !self.links.contains_key(&queued.packet.handle) {
                let _ = queued.completion.send(Err(Error::ChannelClosed));
                continue;
            }
            self.credits.try_acquire(queued.packet.handle);
            let result = self.usb.send(&queued.packet).await;
            let failed = result.is_err();
            if failed {
                self.credits.complete(queued.packet.handle, 1);
            }
            let _ = queued.completion.send(result);
            if failed {
                break;
            }
        }
    }
}
