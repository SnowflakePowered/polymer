use zerocopy::{
    FromBytes, Immutable, IntoBytes, KnownLayout, Unaligned,
    byteorder::little_endian::{U32, U64},
};

const ALARM_DEFAULT: [u8; 2] = [0x00, 0x80];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClockBoard {
    GameBoy,
    GameBoyAdvance,
    Other,
}

impl ClockBoard {
    pub(crate) fn of(platform: &str) -> Self {
        match platform {
            "NINTENDO_GB" | "NINTENDO_GBC" => Self::GameBoy,
            "NINTENDO_GBA" => Self::GameBoyAdvance,
            _ => Self::Other,
        }
    }

    pub(crate) fn ares_clock_size(self) -> Option<usize> {
        match self {
            Self::GameBoy => Some(size_of::<AresMbc3Clock>()),
            Self::GameBoyAdvance => Some(size_of::<S3511aClock>()),
            Self::Other => None,
        }
    }
}

fn valid_host_time(time: u64) -> bool {
    time != 0 && time != u64::MAX
}

#[derive(FromBytes, IntoBytes, KnownLayout, Immutable, Unaligned)]
#[repr(C)]
pub(crate) struct Mbc3Clock {
    current: [U32; 5],
    latched: [U32; 5],
    host_time: U64,
}

const _: () = assert!(size_of::<Mbc3Clock>() == 48);

#[derive(FromBytes, IntoBytes, KnownLayout, Immutable, Unaligned)]
#[repr(C)]
pub(crate) struct AresMbc3Clock {
    registers: [u8; 5],
    host_time: U64,
}

const _: () = assert!(size_of::<AresMbc3Clock>() == 13);

impl Mbc3Clock {
    pub(crate) fn from_ares(bytes: &[u8]) -> Option<Vec<u8>> {
        let ares = AresMbc3Clock::read_from_bytes(bytes).ok()?;
        let registers = ares.registers.map(|register| U32::new(register.into()));
        let clock = Self {
            current: registers,
            latched: registers,
            host_time: ares.host_time,
        };
        valid_host_time(ares.host_time.get()).then(|| clock.as_bytes().to_vec())
    }

    pub(crate) fn to_ares(bytes: &[u8]) -> Option<Vec<u8>> {
        let clock = Self::read_from_bytes(bytes).ok()?;
        let ares = AresMbc3Clock {
            registers: clock.latched.map(|register| register.get() as u8),
            host_time: clock.host_time,
        };
        Some(ares.as_bytes().to_vec())
    }
}

#[derive(FromBytes, IntoBytes, KnownLayout, Immutable, Unaligned)]
#[repr(C)]
pub(crate) struct S3511aClock {
    time: [u8; 7],
    status: u8,
    host_time: U64,
    alarm: [u8; 2],
}

pub(crate) const S3511A_FOOTER: usize = 16;

const _: () = assert!(size_of::<S3511aClock>() == S3511A_FOOTER + 2);

impl S3511aClock {
    pub(crate) fn valid(bytes: &[u8]) -> bool {
        Self::read_from_bytes(bytes).is_ok_and(|clock| valid_host_time(clock.host_time.get()))
    }

    pub(crate) fn from_footer(footer: &[u8], previous: Option<&[u8]>) -> Option<Vec<u8>> {
        let alarm = previous
            .and_then(|bytes| Self::read_from_bytes(bytes).ok())
            .map_or(ALARM_DEFAULT, |clock| clock.alarm);
        let clock = [footer, &alarm].concat();
        Self::valid(&clock).then_some(clock)
    }

    pub(crate) fn footer(bytes: &[u8]) -> Option<&[u8]> {
        Self::ref_from_bytes(bytes)
            .ok()
            .map(|clock| &clock.as_bytes()[..S3511A_FOOTER])
    }
}
