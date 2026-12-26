package gg.polymer.frontend.vfs

import android.content.Context
import android.os.Handler
import android.os.HandlerThread
import android.os.ParcelFileDescriptor
import android.os.ProxyFileDescriptorCallback
import android.os.storage.StorageManager
import android.system.ErrnoException

class ProxyFile private constructor(private val file: Long) : ProxyFileDescriptorCallback() {
    override fun onGetSize(): Long {
        val length = size(file)
        if (length < 0) {
            throw ErrnoException("size", (-length).toInt())
        }
        return length
    }

    override fun onRead(offset: Long, size: Int, data: ByteArray): Int = checked("read", read(file, offset, size, data))

    override fun onWrite(offset: Long, size: Int, data: ByteArray): Int = checked("write", write(file, offset, size, data))

    override fun onFsync() {
        checked("fsync", fsync(file))
    }

    override fun onRelease() {
        release(file)
    }

    companion object {
        private val HANDLER = Handler(HandlerThread("polymer-vfs-proxy").apply { start() }.looper)

        @JvmStatic
        fun open(context: Context, file: Long, write: Boolean): Int {
            val storage = context.getSystemService(StorageManager::class.java)
            val mode = if (write) ParcelFileDescriptor.MODE_READ_WRITE else ParcelFileDescriptor.MODE_READ_ONLY
            return storage.openProxyFileDescriptor(mode, ProxyFile(file), HANDLER).detachFd()
        }

        private fun checked(operation: String, result: Int): Int {
            if (result < 0) {
                throw ErrnoException(operation, -result)
            }
            return result
        }

        @JvmStatic
        private external fun size(file: Long): Long

        @JvmStatic
        private external fun read(file: Long, offset: Long, size: Int, data: ByteArray): Int

        @JvmStatic
        private external fun write(file: Long, offset: Long, size: Int, data: ByteArray): Int

        @JvmStatic
        private external fun fsync(file: Long): Int

        @JvmStatic
        private external fun release(file: Long)
    }
}
