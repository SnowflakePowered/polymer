use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io;

pub(crate) const MAX_IO: usize = 1024 * 1024;
const MAX_FRAME: usize = 8 * MAX_IO;
pub(crate) const REPLY_FRAME: u8 = 0;
pub(crate) const REPLY_DATA: u8 = 1;

#[derive(Serialize, Deserialize)]
pub(crate) enum Request {
    Stat {
        path: Vec<u8>,
    },
    ReadLink {
        path: Vec<u8>,
    },
    List {
        path: Vec<u8>,
    },
    Open {
        path: Vec<u8>,
        read: bool,
        write: bool,
        direct: bool,
    },
    Read {
        handle: u64,
        offset: u64,
        length: usize,
    },
    Write {
        handle: u64,
        offset: u64,
        #[serde(with = "serde_bytes")]
        data: Vec<u8>,
    },
    Close {
        handle: u64,
    },
    Create {
        path: Vec<u8>,
        directory: bool,
        size: Option<u64>,
        readonly: Option<bool>,
    },
    Remove {
        path: Vec<u8>,
        directory: bool,
    },
    Rename {
        source: Vec<u8>,
        target: Vec<u8>,
        replace: bool,
    },
    SetAttributes {
        path: Vec<u8>,
        size: Option<u64>,
        readonly: Option<bool>,
    },
    Sync,
}

#[derive(Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum ItemKind {
    File,
    Directory,
    Symlink,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub(crate) struct WireTime {
    pub secs: i64,
    pub nanos: u32,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Attributes {
    pub kind: ItemKind,
    pub size: u64,
    pub mode: u32,
    pub immutable: bool,
    pub volatile: bool,
    pub modified: WireTime,
    pub changed: WireTime,
    pub created: WireTime,
}
#[derive(Serialize, Deserialize)]
pub(crate) struct Entry {
    pub name: Vec<u8>,
    pub attributes: Attributes,
}
#[derive(Serialize, Deserialize)]
pub(crate) struct Change {
    pub item: Attributes,
    pub directory: Attributes,
    pub destination: Option<Attributes>,
    pub replaced: Option<Attributes>,
}
#[derive(Serialize, Deserialize)]
pub(crate) enum Response {
    Done,
    Direct,
    Attributes(Attributes),
    Changed(Change),
    Link(#[serde(with = "serde_bytes")] Vec<u8>),
    Entries(Vec<Entry>),
    Handle(u64),
    Count(usize),
    Error(i32),
}

pub(crate) struct Frame;
impl Frame {
    pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> io::Result<T> {
        if bytes.len() > MAX_FRAME {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "oversized FSKit packet",
            ));
        }
        let (value, used) = bincode::serde::decode_from_slice(
            bytes,
            bincode::config::standard().with_limit::<MAX_FRAME>(),
        )
        .map_err(io::Error::other)?;
        if used != bytes.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "trailing FSKit frame data",
            ));
        }
        Ok(value)
    }
    pub fn encode(value: &impl Serialize) -> io::Result<Vec<u8>> {
        let bytes = bincode::serde::encode_to_vec(value, bincode::config::standard())
            .map_err(io::Error::other)?;
        if bytes.len() > MAX_FRAME {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "oversized FSKit frame",
            ));
        }
        Ok(bytes)
    }
    pub fn encode_reply(value: &impl Serialize) -> io::Result<Vec<u8>> {
        let mut bytes = vec![REPLY_FRAME];
        bincode::serde::encode_into_std_write(value, &mut bytes, bincode::config::standard())
            .map_err(io::Error::other)?;
        if bytes.len() > MAX_FRAME {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "oversized FSKit frame",
            ));
        }
        Ok(bytes)
    }
    pub fn decode_reply(bytes: &[u8]) -> io::Result<Response> {
        let (&REPLY_FRAME, payload) = bytes.split_first().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "unexpected FSKit reply tag")
        })?
        else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unexpected FSKit reply tag",
            ));
        };
        Self::decode(payload)
    }
    pub fn decode_read_reply(bytes: &[u8]) -> io::Result<Result<&[u8], i32>> {
        match bytes.split_first() {
            Some((&REPLY_DATA, payload)) => {
                if payload.len() > MAX_IO {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "oversized FSKit read payload",
                    ));
                }
                Ok(Ok(payload))
            }
            Some((&REPLY_FRAME, payload)) => match Self::decode::<Response>(payload)? {
                Response::Error(code) => Ok(Err(code)),
                _ => Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "unexpected FSKit read response",
                )),
            },
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unexpected FSKit reply tag",
            )),
        }
    }
}
