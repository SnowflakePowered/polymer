use std::io;
use zerocopy::{FromBytes, Immutable, IntoBytes, KnownLayout, byteorder::little_endian::I32};

/// DsHidMini sys/IPC.h v3.3.1187.0; enums and UINT32s are little endian.
#[derive(FromBytes, IntoBytes, KnownLayout, Immutable)]
#[repr(C)]
pub(crate) struct Header {
    kind: u32,
    target: u32,
    command: u32,
    slot: u32,
    size: u32,
}

const _: () = assert!(std::mem::size_of::<Header>() == 20);

/// BD_ADDR is six bytes; the native struct has two trailing pad bytes.
#[derive(FromBytes, IntoBytes, KnownLayout, Immutable)]
#[repr(C)]
pub(crate) struct PairRequest {
    header: Header,
    address: [u8; 6],
    padding: [u8; 2],
}

const _: () = assert!(std::mem::size_of::<PairRequest>() == 28);

impl PairRequest {
    pub fn new(slot: u32, address: [u8; 6]) -> Self {
        Self {
            header: Header {
                kind: 2,
                target: 2,
                command: 1,
                slot,
                size: 28,
            },
            address,
            padding: [0; 2],
        }
    }
}

#[derive(FromBytes, IntoBytes, KnownLayout, Immutable)]
#[repr(C)]
pub(crate) struct PairReply {
    header: Header,
    write_status: I32,
    readback_status: I32,
}

const _: () = assert!(std::mem::size_of::<PairReply>() == 28);

impl PairReply {
    pub fn validate(&self, slot: u32) -> io::Result<()> {
        let header = &self.header;
        if (
            header.kind,
            header.target,
            header.command,
            header.slot,
            header.size,
        ) != (4, 3, 1, slot, 28)
        {
            return Err(io::Error::other(
                "unexpected DsHidMini pairing reply; no verified pairing",
            ));
        }
        for (name, status) in [
            ("write", self.write_status.get()),
            ("readback", self.readback_status.get()),
        ] {
            if status < 0 {
                return Err(io::Error::other(format!(
                    "DsHidMini pairing {name} failed: NTSTATUS 0x{:08X}",
                    status as u32
                )));
            }
        }
        Ok(())
    }
}

impl Header {
    pub fn legacy_slot(bytes: &[u8]) -> io::Result<u32> {
        // v3.3 packs UINT32 SlotIndex + 49-byte DS3 report without padding.
        let slots: Vec<_> = bytes
            .as_chunks::<53>()
            .0
            .iter()
            .take(255)
            .enumerate()
            .filter_map(|(index, record)| {
                let slot = u32::from_le_bytes(record[..4].try_into().unwrap());
                (slot != 0).then_some((index as u32 + 1, slot))
            })
            .collect();
        match slots.as_slice() {
            [(expected, slot)] if expected == slot => Ok(*slot),
            _ => Err(io::Error::other(
                "DsHidMini legacy IPC needs exactly one active controller; disconnect other DsHidMini controllers and refresh",
            )),
        }
    }
}
