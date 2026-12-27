package gg.polymer.frontend

import android.media.AudioFormat
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaDataSource
import android.media.MediaExtractor
import android.media.MediaFormat
import java.io.Closeable
import java.nio.ByteBuffer
import java.nio.ByteOrder

class ShellVideo(path: String?, bytes: ByteArray?) : Closeable {
    private class Memory(private val data: ByteArray) : MediaDataSource() {
        override fun getSize() = data.size.toLong()
        override fun close() = Unit
        override fun readAt(position: Long, target: ByteArray, offset: Int, size: Int): Int {
            if (position !in 0 until getSize()) return -1
            val start = position.toInt()
            val count = minOf(size, data.size - start)
            data.copyInto(target, offset, start, start + count)
            return count
        }
    }

    private class Track(val extractor: MediaExtractor, val codec: MediaCodec, val format: MediaFormat) : Closeable {
        val info = MediaCodec.BufferInfo()
        private var queuedEnd = false
        private var finished = false

        private fun feed() {
            if (queuedEnd) return
            val index = codec.dequeueInputBuffer(0)
            if (index < 0) return
            val size = extractor.readSampleData(checkNotNull(codec.getInputBuffer(index)), 0)
            if (size < 0) {
                codec.queueInputBuffer(index, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
                queuedEnd = true
            } else {
                codec.queueInputBuffer(index, 0, size, extractor.sampleTime, 0)
                extractor.advance()
            }
        }

        fun <T> next(read: (Int) -> T): T? {
            val start = System.nanoTime()
            while (!finished) {
                check(System.nanoTime() - start < 5_000_000_000L) { "Video decoder timed out" }
                feed()
                val index = codec.dequeueOutputBuffer(info, 2000)
                if (index < 0) continue
                try {
                    finished = info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0
                    if (info.size > 0 && info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0) return read(index)
                } finally {
                    codec.releaseOutputBuffer(index, false)
                }
            }
            return null
        }

        fun seek(time: Long) {
            extractor.seekTo(time, MediaExtractor.SEEK_TO_PREVIOUS_SYNC)
            codec.flush()
            queuedEnd = false
            finished = false
        }

        override fun close() {
            try { codec.release() } finally { extractor.release() }
        }
    }

    private fun open(path: String?, bytes: ByteArray?, type: String): Track? {
        val extractor = MediaExtractor()
        var decoder: MediaCodec? = null
        try {
            if (path != null) extractor.setDataSource(path)
            else extractor.setDataSource(Memory(checkNotNull(bytes)))
            for (index in 0 until extractor.trackCount) {
                val format = extractor.getTrackFormat(index)
                val mime = format.getString(MediaFormat.KEY_MIME) ?: continue
                if (!mime.startsWith(type)) continue
                extractor.selectTrack(index)
                if (type == "video/") {
                    format.setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatYUV420Flexible)
                } else {
                    format.setInteger(MediaFormat.KEY_PCM_ENCODING, AudioFormat.ENCODING_PCM_16BIT)
                }
                decoder = MediaCodec.createDecoderByType(mime)
                decoder.configure(format, null, null, 0)
                decoder.start()
                return Track(extractor, decoder, format)
            }
            extractor.release()
            return null
        } catch (error: Throwable) {
            decoder?.release()
            extractor.release()
            throw error
        }
    }

    private val video = checkNotNull(open(path, bytes, "video/")) { "Missing video track" }
    private val audio = try { open(path, bytes, "audio/") } catch (error: Exception) {
        android.util.Log.w("Polymer", "Cannot decode video audio", error)
        null
    }
    @JvmField val width = video.format.getInteger(MediaFormat.KEY_WIDTH)
    @JvmField val height = video.format.getInteger(MediaFormat.KEY_HEIGHT)
    @JvmField val duration = video.format.getLong(MediaFormat.KEY_DURATION, 0L)
    @JvmField val frameRate = video.format.getNumber(MediaFormat.KEY_FRAME_RATE, 30).toInt().coerceIn(1, 240)
    @JvmField val rate = audio?.format?.getInteger(MediaFormat.KEY_SAMPLE_RATE) ?: 0
    @JvmField val channels = audio?.format?.getInteger(MediaFormat.KEY_CHANNEL_COUNT) ?: 0
    @JvmField var timestamp = 0L

    fun readVideo(spare: ByteBuffer?): ByteBuffer? = video.next { index ->
        timestamp = video.info.presentationTimeUs
        val output = video.codec.getOutputFormat(index)
        checkNotNull(video.codec.getOutputImage(index)).use { image ->
            val planes = image.planes
            check(planes.size == 3 && image.format == android.graphics.ImageFormat.YUV_420_888)
            val crop = image.cropRect
            val size = (64 + planes.sumOf { it.buffer.remaining() } + 3) and -4
            val packed = spare?.takeIf { it.capacity() == size } ?: ByteBuffer.allocateDirect(size)
            packed.clear()
            packed.order(ByteOrder.LITTLE_ENDIAN)
            packed.putInt(crop.width()).putInt(crop.height())
            packed.putInt(output.getInteger(MediaFormat.KEY_COLOR_STANDARD, 0))
            packed.putInt(output.getInteger(MediaFormat.KEY_COLOR_RANGE, 0))
            var offset = 64
            planes.forEachIndexed { i, plane ->
                val divisor = if (i == 0) 1 else 2
                val origin = crop.top / divisor * plane.rowStride + crop.left / divisor * plane.pixelStride
                packed.putInt(offset + origin).putInt(plane.rowStride).putInt(plane.pixelStride).putInt(0)
                offset += plane.buffer.remaining()
            }
            packed.position(64)
            planes.forEach { packed.put(it.buffer) }
            packed
        }
    }

    fun readAudio(): FloatArray? {
        val track = audio ?: return null
        return track.next { index ->
            timestamp = track.info.presentationTimeUs
            val pcm = checkNotNull(track.codec.getOutputBuffer(index)).order(ByteOrder.nativeOrder())
            val encoding = track.codec.getOutputFormat(index).getInteger(MediaFormat.KEY_PCM_ENCODING, AudioFormat.ENCODING_PCM_16BIT)
            if (encoding == AudioFormat.ENCODING_PCM_FLOAT) {
                FloatArray(pcm.remaining() / 4).also { pcm.asFloatBuffer().get(it) }
            } else {
                check(encoding == AudioFormat.ENCODING_PCM_16BIT)
                FloatArray(pcm.remaining() / 2) { pcm.short / 32768f }
            }
        }
    }

    fun seek(time: Long) {
        video.seek(time)
        audio?.seek(time)
    }

    override fun close() {
        try { video.close() } finally { audio?.close() }
    }
}
