package gg.polymer.vfs;

import android.content.Context;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.ParcelFileDescriptor;
import android.os.ProxyFileDescriptorCallback;
import android.os.storage.StorageManager;
import android.system.ErrnoException;

import java.io.IOException;

public final class ProxyFile extends ProxyFileDescriptorCallback {
    private static final Handler HANDLER;

    static {
        HandlerThread thread = new HandlerThread("polymer-vfs-proxy");
        thread.start();
        HANDLER = new Handler(thread.getLooper());
    }

    private final long file;

    private ProxyFile(long file) {
        this.file = file;
    }

    static int open(Context context, long file, boolean write) throws IOException {
        StorageManager storage = context.getSystemService(StorageManager.class);
        int mode = write ? ParcelFileDescriptor.MODE_READ_WRITE : ParcelFileDescriptor.MODE_READ_ONLY;
        return storage.openProxyFileDescriptor(mode, new ProxyFile(file), HANDLER).detachFd();
    }

    @Override
    public long onGetSize() throws ErrnoException {
        long size = size(file);
        if (size < 0) {
            throw new ErrnoException("size", (int) -size);
        }
        return size;
    }

    @Override
    public int onRead(long offset, int size, byte[] data) throws ErrnoException {
        return checked("read", read(file, offset, size, data));
    }

    @Override
    public int onWrite(long offset, int size, byte[] data) throws ErrnoException {
        return checked("write", write(file, offset, size, data));
    }

    @Override
    public void onFsync() throws ErrnoException {
        checked("fsync", fsync(file));
    }

    @Override
    public void onRelease() {
        release(file);
    }

    private static int checked(String operation, int result) throws ErrnoException {
        if (result < 0) {
            throw new ErrnoException(operation, -result);
        }
        return result;
    }

    private static native long size(long file);

    private static native int read(long file, long offset, int size, byte[] data);

    private static native int write(long file, long offset, int size, byte[] data);

    private static native int fsync(long file);

    private static native void release(long file);
}
