use atrac9::{Atrac9Config, Decoder};
use blitz_traits::net::Bytes;
use libatrac::{Atrac3Decoder, Atrac3PlusDecoder, AtracCodec, AtracWave};
use rodio::{ChannelCount, SampleRate, Source, source::SeekError};
use std::time::Duration;

enum Codec {
    Three(Box<Atrac3Decoder>),
    Plus(Box<Atrac3PlusDecoder>),
    Nine(Box<Decoder>),
}

impl Codec {
    fn open(wave: &AtracWave<'_>) -> Option<(Self, usize)> {
        let channels = wave.channels();
        let size = wave.block_align() as usize;
        Some(match wave.codec() {
            AtracCodec::Atrac3 => (
                Self::Three(Box::new(
                    Atrac3Decoder::new_with_options(channels, size, wave.atrac3_joint_stereo())
                        .ok()?,
                )),
                libatrac::atrac3::FRAME_SAMPLES,
            ),
            AtracCodec::Atrac3Plus => (
                Self::Plus(Box::new(Atrac3PlusDecoder::new(channels, size).ok()?)),
                libatrac::atrac3plus::FRAME_SAMPLES,
            ),
            AtracCodec::Atrac9 => {
                let config = Atrac9Config::parse(wave.at9_config()?.raw).ok()?;
                (
                    Self::Nine(Box::new(Decoder::new(config))),
                    config.superframe_samples(),
                )
            }
        })
    }

    fn decode(&mut self, packet: &[u8], pcm: &mut [f32]) -> Option<usize> {
        match self {
            Self::Three(decoder) => decoder.decode_f32_planar(packet, pcm).ok(),
            Self::Plus(decoder) => decoder.decode_f32_planar(packet, pcm).ok(),
            Self::Nine(decoder) => Some(
                decoder
                    .decode_superframe_f32(packet, pcm)
                    .ok()?
                    .samples_written,
            ),
        }
    }
}

pub(super) struct Atrac {
    data: Bytes,
    codec: Codec,
    channels: ChannelCount,
    rate: SampleRate,
    packet_bytes: usize,
    packet_samples: usize,
    delay: usize,
    samples: usize,
    position: usize,
    skip: usize,
    remaining: usize,
    pcm: Vec<f32>,
    pending: std::ops::Range<usize>,
}

impl Atrac {
    pub fn open(bytes: &Bytes) -> Option<Self> {
        let wave = AtracWave::parse(bytes).ok()?;
        let (codec, packet_samples) = Codec::open(&wave)?;
        let delay = wave
            .fact()
            .and_then(|fact| fact.encoder_delay_samples)
            .unwrap_or(0) as usize;
        let available = wave
            .packet_count()
            .checked_mul(packet_samples)?
            .checked_sub(delay)?;
        let samples = wave
            .fact()
            .map_or(available, |fact| fact.total_samples as usize)
            .min(available);
        if samples == 0 {
            return None;
        }
        let mut source = Self {
            data: bytes.slice_ref(wave.data()),
            codec,
            channels: ChannelCount::new(wave.channels())?,
            rate: SampleRate::new(wave.sample_rate())?,
            packet_bytes: wave.block_align() as usize,
            packet_samples,
            delay,
            samples,
            position: 0,
            skip: delay,
            remaining: samples,
            pcm: vec![0.; packet_samples * wave.channels() as usize],
            pending: 0..0,
        };
        source.fill()?;
        Some(source)
    }

    fn fill(&mut self) -> Option<()> {
        while self.pending.is_empty() {
            if self.remaining == 0 {
                return None;
            }
            let end = self.position + self.packet_bytes;
            let packet = self.data.get(self.position..end)?;
            let decoded = self.codec.decode(packet, &mut self.pcm)?;
            self.position = end;
            let start = self.skip.min(decoded);
            self.skip -= start;
            let count = (decoded - start).min(self.remaining);
            self.remaining -= count;
            let channels = self.channels.get() as usize;
            self.pending = start * channels..(start + count) * channels;
        }
        Some(())
    }
}

impl Iterator for Atrac {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.pending.is_empty() {
            self.fill()?;
        }
        let index = self.pending.next()?;
        let index = if matches!(self.codec, Codec::Nine(_)) || self.channels.get() == 1 {
            index
        } else {
            index / 2 + (index % 2) * self.packet_samples
        };
        Some(self.pcm[index])
    }
}

impl Source for Atrac {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        self.channels
    }
    fn sample_rate(&self) -> SampleRate {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        Some(Duration::from_secs_f64(
            self.samples as f64 / self.rate.get() as f64,
        ))
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let sample = ((pos.as_secs_f64() * self.rate.get() as f64) as usize).min(self.samples);
        let target = self.delay + sample;
        let frame = (target / self.packet_samples).saturating_sub(2);
        self.position = frame * self.packet_bytes;
        self.pending = 0..0;
        match &mut self.codec {
            Codec::Three(decoder) => decoder.reset(),
            Codec::Plus(decoder) => decoder.reset(),
            Codec::Nine(decoder) => decoder.reset(),
        }
        self.skip = target - frame * self.packet_samples;
        self.remaining = self.samples - sample;
        Ok(())
    }
}
