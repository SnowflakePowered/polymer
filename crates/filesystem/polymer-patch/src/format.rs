use crate::{Error, Image, Records};
use formatkit_patch::{bps::BpsPatch, ups::UpsPatch};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Format {
    pub id: &'static str,
    pub platforms: &'static [&'static str],
}

impl Format {
    pub const BPS: Self = Self::new("patch.bps", &[]);
    pub const UPS: Self = Self::new("patch.ups", &[]);
    pub const IPS: Self = Self::new("patch.ips", &[]);
    pub const IPS32: Self = Self::new("patch.ips32", &[]);
    pub const PPF: Self = Self::new("patch.ppf", &[]);
    pub const XDELTA: Self = Self::new("patch.xdelta", &[]);
    pub const APS_GBA: Self = Self::new("patch.aps.gba", &["NINTENDO_GBA"]);
    pub const APS_N64: Self = Self::new("patch.aps.n64", &["NINTENDO_N64"]);
    pub const ALL: &[Self] = &[
        Self::BPS,
        Self::UPS,
        Self::IPS,
        Self::IPS32,
        Self::PPF,
        Self::XDELTA,
        Self::APS_GBA,
        Self::APS_N64,
    ];

    const fn new(id: &'static str, platforms: &'static [&'static str]) -> Self {
        Self { id, platforms }
    }

    pub fn supports(self, platform: &str) -> bool {
        self.platforms.is_empty() || self.platforms.contains(&platform)
    }

    pub fn fixed_disc(self) -> bool {
        matches!(self, Self::IPS | Self::IPS32 | Self::PPF)
    }

    pub fn get(id: &str) -> Option<&'static Self> {
        Self::ALL.iter().find(|format| format.id == id)
    }
}

pub trait PatchFormat: Send + Sync {
    fn format(&self) -> Format;

    fn source(&self) -> Option<Image> {
        None
    }
    fn target(&self) -> Option<Image> {
        None
    }

    fn into_records(self: Box<Self>) -> Result<Records, Error>;
}

macro_rules! formatkit {
    ($ty:ty, $format:expr) => {
        impl PatchFormat for $ty {
            fn format(&self) -> Format {
                $format
            }
            fn source(&self) -> Option<Image> {
                Some(Image {
                    size: self.source_size,
                    crc32: self.source_crc32,
                })
            }
            fn target(&self) -> Option<Image> {
                Some(Image {
                    size: self.target_size,
                    crc32: self.target_crc32,
                })
            }
            fn into_records(self: Box<Self>) -> Result<Records, Error> {
                Records::try_from(*self)
            }
        }
    };
}

formatkit!(BpsPatch, Format::BPS);
formatkit!(UpsPatch, Format::UPS);
