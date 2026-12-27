use jni::objects::{GlobalRef, JByteBuffer, JFloatArray, JObject, JValue};
use polymer_composition::{AudioChunk, AudioFormat, MediaReader, VideoFrame, VideoSource};
use polymer_jni::{JavaClass, Jvm};
use std::{
    error::Error,
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    time::Duration,
};

static READER: JavaClass = JavaClass::new("gg.polymer.frontend.ShellVideo");

pub(super) struct Frame {
    buffer: GlobalRef,
    recycle: SyncSender<GlobalRef>,
}

impl Frame {
    pub fn bytes(&self) -> Result<&[u8], Box<dyn Error>> {
        let (ptr, len) = Jvm::with(|env, _| {
            let buffer: &JByteBuffer = self.buffer.as_obj().into();
            Ok((
                env.get_direct_buffer_address(buffer)?,
                env.get_direct_buffer_capacity(buffer)?,
            ))
        })?;
        Ok(unsafe { std::slice::from_raw_parts(ptr, len) })
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        let _ = self.recycle.try_send(self.buffer.clone());
    }
}

pub(super) struct AndroidReader {
    recycle: SyncSender<GlobalRef>,
    spare: Receiver<GlobalRef>,
    object: GlobalRef,
    size: (u32, u32),
    duration: Option<Duration>,
    interval: Duration,
    audio: Option<AudioFormat>,
}

impl AndroidReader {
    pub fn open(source: VideoSource) -> Result<Self, Box<dyn Error>> {
        let reader = READER.with(|env, _, class| {
            let (path, data) = match source {
                VideoSource::File(path) => (
                    JObject::from(env.new_string(path.to_string_lossy())?),
                    JObject::null(),
                ),
                VideoSource::Memory(bytes) => (
                    JObject::null(),
                    JObject::from(env.byte_array_from_slice((*bytes).as_ref())?),
                ),
            };
            let object = env.new_object(
                class,
                "(Ljava/lang/String;[B)V",
                &[JValue::Object(&path), JValue::Object(&data)],
            )?;
            let mut number = |key| {
                env.get_field(&object, key, "I")?
                    .i()
                    .map(|n| n.max(0) as u32)
            };
            let size = (number("width")?, number("height")?);
            let sample_rate = number("rate")?;
            let channels = number("channels")? as u16;
            let interval =
                Duration::from_micros(1_000_000 / u64::from(number("frameRate")?.max(1)));
            let duration = env.get_field(&object, "duration", "J")?.j()?;
            let (recycle, spare) = sync_channel(3);
            Ok(Self {
                recycle,
                spare,
                object: env.new_global_ref(object)?,
                size,
                duration: (duration > 0).then(|| Duration::from_micros(duration as u64)),
                interval,
                audio: (sample_rate > 0 && channels > 0).then_some(AudioFormat {
                    sample_rate,
                    channels,
                }),
            })
        })?;
        if reader.size.0 == 0 || reader.size.1 == 0 || reader.size.0.max(reader.size.1) > 8192 {
            return Err("unsupported video dimensions".into());
        }
        Ok(reader)
    }

    fn time(&self, env: &mut jni::JNIEnv<'_>) -> jni::errors::Result<Duration> {
        let timestamp = env.get_field(&self.object, "timestamp", "J")?.j()?;
        Ok(Duration::from_micros(timestamp.max(0) as u64))
    }
}

impl MediaReader for AndroidReader {
    type Image = Frame;

    fn duration(&self) -> Option<Duration> {
        self.duration
    }
    fn extent(&self) -> (u32, u32) {
        self.size
    }
    fn audio(&self) -> Option<AudioFormat> {
        self.audio
    }

    fn read_video(&mut self) -> Result<Option<VideoFrame<Self::Image>>, Box<dyn Error>> {
        Ok(Jvm::with(|env, _| {
            let spare = self.spare.try_recv().ok();
            let null = JObject::null();
            let input = spare.as_ref().map_or(&null, GlobalRef::as_obj);
            let frame = env
                .call_method(
                    &self.object,
                    "readVideo",
                    "(Ljava/nio/ByteBuffer;)Ljava/nio/ByteBuffer;",
                    &[JValue::Object(input)],
                )?
                .l()?;
            if frame.is_null() {
                return Ok(None);
            }
            let time = self.time(env)?;
            let image = Frame {
                buffer: env.new_global_ref(frame)?,
                recycle: self.recycle.clone(),
            };
            Ok(Some(VideoFrame {
                time,
                end: time + self.interval,
                image,
            }))
        })?)
    }

    fn read_audio(&mut self) -> Result<Option<AudioChunk>, Box<dyn Error>> {
        Ok(Jvm::with(|env, _| {
            let chunk = env
                .call_method(&self.object, "readAudio", "()[F", &[])?
                .l()?;
            if chunk.is_null() {
                return Ok(None);
            }
            let array = JFloatArray::from(chunk);
            let mut samples = vec![0.; env.get_array_length(&array)? as usize];
            env.get_float_array_region(array, 0, &mut samples)?;
            Ok(Some(AudioChunk {
                time: self.time(env)?,
                samples,
            }))
        })?)
    }

    fn seek(&mut self, position: Duration) -> Result<(), Box<dyn Error>> {
        Jvm::with(|env, _| {
            env.call_method(
                &self.object,
                "seek",
                "(J)V",
                &[JValue::Long(
                    position.as_micros().min(i64::MAX as u128) as i64
                )],
            )?;
            Ok(())
        })?;
        Ok(())
    }
}

impl Drop for AndroidReader {
    fn drop(&mut self) {
        let _ = Jvm::with(|env, _| env.call_method(&self.object, "close", "()V", &[])?.v());
    }
}
