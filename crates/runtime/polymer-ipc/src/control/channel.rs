use zerocopy::{
    FromBytes, Immutable, IntoBytes, KnownLayout,
    little_endian::{U32, U64},
};

#[derive(FromBytes, IntoBytes, KnownLayout, Immutable)]
#[repr(C)]
struct Header {
    channel: U32,
    id: U64,
}

/// One request or reply on a plugin channel: the channel, the request it belongs to, and its bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChannelFrame {
    pub channel: u32,
    pub id: u64,
    pub data: Vec<u8>,
}

impl ChannelFrame {
    pub fn encode(&self) -> Vec<u8> {
        let header = Header {
            channel: U32::new(self.channel),
            id: U64::new(self.id),
        };
        [header.as_bytes(), &self.data].concat()
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let (header, data) = Header::ref_from_prefix(bytes).ok()?;
        Some(Self {
            channel: header.channel.get(),
            id: header.id.get(),
            data: data.to_vec(),
        })
    }
}
