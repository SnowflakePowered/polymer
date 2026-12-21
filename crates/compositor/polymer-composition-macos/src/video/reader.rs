use objc2::{rc::Retained, runtime::AnyObject};
use objc2_av_foundation::{
    AVAssetReader, AVAssetReaderStatus, AVAssetReaderTrackOutput, AVAssetTrack, AVMediaTypeAudio,
    AVMediaTypeVideo, AVURLAsset,
};
use objc2_core_foundation::CFRetained;
use objc2_core_media::{
    CMAudioFormatDescriptionGetStreamBasicDescription, CMSampleBuffer, CMTime, CMTimeRange,
    kCMTimePositiveInfinity,
};
use objc2_core_video::CVPixelBuffer;
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};
use polymer_composition::{AudioChunk, AudioFormat, MediaReader, VideoFrame, VideoSource};
use std::{error::Error, io::Write, ptr::NonNull, time::Duration};

const LINEAR_PCM: u32 = u32::from_be_bytes(*b"lpcm");
const BGRA: u32 = u32::from_be_bytes(*b"BGRA");

/// A decoded IOSurface-backed frame, retained until it leaves the screen.
pub(super) struct PixelBuffer(pub CFRetained<CVPixelBuffer>);
// SAFETY: CoreVideo pixel buffers are reference counted and immutable once
// decoded; the rasterizing thread only reads their IOSurface.
unsafe impl Send for PixelBuffer {}
// SAFETY: as above, no thread mutates a decoded pixel buffer.
unsafe impl Sync for PixelBuffer {}

struct Outputs {
    reader: Retained<AVAssetReader>,
    video: Retained<AVAssetReaderTrackOutput>,
    audio: Option<Retained<AVAssetReaderTrackOutput>>,
}

/// Decodes a media file's first video and audio tracks from a position.
pub(super) struct AssetReader {
    asset: Retained<AVURLAsset>,
    video_track: Retained<AVAssetTrack>,
    audio_track: Option<Retained<AVAssetTrack>>,
    outputs: Outputs,
    first_audio: Option<Retained<CMSampleBuffer>>,
    duration: Option<Duration>,
    width: u32,
    height: u32,
    audio: Option<AudioFormat>,
    _file: Option<tempfile::NamedTempFile>,
}

impl AssetReader {
    pub fn open(source: &VideoSource) -> Result<Self, Box<dyn Error>> {
        let (path, file) = match source {
            VideoSource::File(path) => (path.clone(), None),
            VideoSource::Memory(bytes) => {
                let mut file = tempfile::Builder::new()
                    .prefix("polymer-video-")
                    .tempfile()?;
                file.write_all((**bytes).as_ref())?;
                (file.path().to_owned(), Some(file))
            }
        };
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        let asset = unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) };
        #[allow(deprecated)]
        let (video_track, audio_track, duration) = unsafe {
            let video = AVMediaTypeVideo.ok_or("AVFoundation has no video media type")?;
            let audio = AVMediaTypeAudio.ok_or("AVFoundation has no audio media type")?;
            (
                asset
                    .tracksWithMediaType(video)
                    .firstObject()
                    .ok_or("media has no video track")?,
                asset.tracksWithMediaType(audio).firstObject(),
                Self::duration_of(asset.duration()),
            )
        };
        let size = unsafe { video_track.naturalSize() };
        let outputs = Self::start(&asset, &video_track, audio_track.as_deref(), Duration::ZERO)?;
        let mut reader = Self {
            asset,
            video_track,
            audio_track,
            outputs,
            first_audio: None,
            duration,
            width: size.width.round().max(1.) as u32,
            height: size.height.round().max(1.) as u32,
            audio: None,
            _file: file,
        };
        reader.first_audio = reader.next_audio();
        reader.audio = reader.first_audio.as_deref().and_then(Self::audio_format);
        Ok(reader)
    }

    fn duration_of(time: CMTime) -> Option<Duration> {
        let seconds = unsafe { time.seconds() };
        (seconds.is_finite() && seconds >= 0.).then(|| Duration::from_secs_f64(seconds))
    }

    fn settings(
        entries: &[(&str, Retained<AnyObject>)],
    ) -> Retained<NSDictionary<NSString, AnyObject>> {
        let keys = entries
            .iter()
            .map(|(key, _)| NSString::from_str(key))
            .collect::<Vec<_>>();
        let keys = keys.iter().map(|key| &**key).collect::<Vec<_>>();
        let values = entries
            .iter()
            .map(|(_, value)| &**value)
            .collect::<Vec<_>>();
        NSDictionary::from_slices(&keys, &values)
    }

    fn start(
        asset: &AVURLAsset,
        video_track: &AVAssetTrack,
        audio_track: Option<&AVAssetTrack>,
        position: Duration,
    ) -> Result<Outputs, Box<dyn Error>> {
        let reader = unsafe { AVAssetReader::assetReaderWithAsset_error(asset) }
            .map_err(|error| error.localizedDescription().to_string())?;
        let number = |value: u32| -> Retained<AnyObject> { NSNumber::new_u32(value).into() };
        let flag = |value: bool| -> Retained<AnyObject> { NSNumber::new_bool(value).into() };
        let video_settings = Self::settings(&[
            ("PixelFormatType", number(BGRA)),
            (
                "IOSurfaceProperties",
                NSDictionary::<NSString, AnyObject>::new().into(),
            ),
        ]);
        let video = unsafe {
            AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(
                video_track,
                Some(&video_settings),
            )
        };
        unsafe {
            video.setAlwaysCopiesSampleData(false);
            reader.addOutput(&video);
        }
        let audio = audio_track.map(|track| {
            let settings = Self::settings(&[
                ("AVFormatIDKey", number(LINEAR_PCM)),
                ("AVLinearPCMBitDepthKey", number(32)),
                ("AVLinearPCMIsFloatKey", flag(true)),
                ("AVLinearPCMIsNonInterleaved", flag(false)),
                ("AVLinearPCMIsBigEndianKey", flag(false)),
            ]);
            let output = unsafe {
                AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(
                    track,
                    Some(&settings),
                )
            };
            unsafe { reader.addOutput(&output) };
            output
        });
        unsafe {
            reader.setTimeRange(CMTimeRange {
                start: CMTime::with_seconds(position.as_secs_f64(), 600),
                duration: kCMTimePositiveInfinity,
            });
            if !reader.startReading() {
                let error = reader
                    .error()
                    .map(|error| error.localizedDescription().to_string());
                return Err(error
                    .unwrap_or_else(|| "AVAssetReader did not start".into())
                    .into());
            }
        }
        Ok(Outputs {
            reader,
            video,
            audio,
        })
    }

    fn failed(&self) -> Result<(), Box<dyn Error>> {
        if unsafe { self.outputs.reader.status() } != AVAssetReaderStatus::Failed {
            return Ok(());
        }
        let error = unsafe { self.outputs.reader.error() }
            .map(|error| error.localizedDescription().to_string());
        Err(error
            .unwrap_or_else(|| "decoding media failed".into())
            .into())
    }

    fn time(buffer: &CMSampleBuffer) -> (Duration, Duration) {
        let time =
            Self::duration_of(unsafe { buffer.presentation_time_stamp() }).unwrap_or_default();
        let length = Self::duration_of(unsafe { buffer.duration() }).unwrap_or_default();
        (time, time + length)
    }

    fn next_audio(&self) -> Option<Retained<CMSampleBuffer>> {
        unsafe { self.outputs.audio.as_ref()?.copyNextSampleBuffer() }
    }

    fn audio_format(sample: &CMSampleBuffer) -> Option<AudioFormat> {
        let description = unsafe { sample.format_description() }?;
        let basic = unsafe { CMAudioFormatDescriptionGetStreamBasicDescription(&description) };
        let basic = unsafe { basic.as_ref() }?;
        Some(AudioFormat {
            sample_rate: basic.mSampleRate.round() as u32,
            channels: basic.mChannelsPerFrame as u16,
        })
    }
}

impl MediaReader for AssetReader {
    type Image = PixelBuffer;

    fn duration(&self) -> Option<Duration> {
        self.duration
    }

    fn extent(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn audio(&self) -> Option<AudioFormat> {
        self.audio
    }

    fn read_video(&mut self) -> Result<Option<VideoFrame<PixelBuffer>>, Box<dyn Error>> {
        while let Some(sample) = unsafe { self.outputs.video.copyNextSampleBuffer() } {
            let Some(image) = (unsafe { sample.image_buffer() }) else {
                continue;
            };
            let (time, end) = Self::time(&sample);
            return Ok(Some(VideoFrame {
                time,
                end,
                image: PixelBuffer(image),
            }));
        }
        self.failed()?;
        Ok(None)
    }

    fn read_audio(&mut self) -> Result<Option<AudioChunk>, Box<dyn Error>> {
        let Some(sample) = self.first_audio.take().or_else(|| self.next_audio()) else {
            self.failed()?;
            return Ok(None);
        };
        let (time, _) = Self::time(&sample);
        let Some(data) = (unsafe { sample.data_buffer() }) else {
            return Ok(Some(AudioChunk {
                time,
                samples: Vec::new(),
            }));
        };
        let length = unsafe { data.data_length() };
        let mut samples = vec![0f32; length / size_of::<f32>()];
        let status = unsafe {
            data.copy_data_bytes(
                0,
                samples.len() * size_of::<f32>(),
                NonNull::new(samples.as_mut_ptr().cast()).expect("samples are allocated"),
            )
        };
        if status != 0 {
            return Err(format!("copying decoded audio failed ({status})").into());
        }
        Ok(Some(AudioChunk { time, samples }))
    }

    fn seek(&mut self, position: Duration) -> Result<(), Box<dyn Error>> {
        self.outputs = Self::start(
            &self.asset,
            &self.video_track,
            self.audio_track.as_deref(),
            position,
        )?;
        self.first_audio = None;
        Ok(())
    }
}
