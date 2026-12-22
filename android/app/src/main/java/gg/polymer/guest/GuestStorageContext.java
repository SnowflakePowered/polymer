package gg.polymer.guest;

import android.content.Context;
import android.content.ContextWrapper;

import java.io.File;
import java.io.IOException;
import java.io.UncheckedIOException;
import java.lang.reflect.Field;
import java.nio.file.Files;

/**
 * Gives a guest component its own package name and the directories Android would give the guest's package.
 * System services still see Polymer's package, which is the one Android checks callers against.
 */
final class GuestStorageContext extends ContextWrapper {
    private final File dataDir;
    private final File cacheDir;
    private Context services;

    private GuestStorageContext(Context base, File dataDir, File cacheDir) {
        super(base);
        this.dataDir = dataDir;
        this.cacheDir = cacheDir;
    }

    static void install(ContextWrapper component, File dataDir, File cacheDir) {
        try {
            Field base = ContextWrapper.class.getDeclaredField("mBase");
            base.setAccessible(true);
            Context original = (Context) base.get(component);
            base.set(component, new GuestStorageContext(original, dataDir, cacheDir));
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("cannot install guest storage context", e);
        }
    }

    @Override
    public String getPackageName() {
        return dataDir.getName();
    }

    @Override
    public Object getSystemService(String name) {
        if (services == null) {
            services = getBaseContext().createAttributionContext(getBaseContext().getAttributionTag());
        }
        return services.getSystemService(name);
    }

    @Override
    public File getDataDir() {
        return ensureDirectory(dataDir);
    }

    @Override
    public File getFilesDir() {
        return ensureDirectory(new File(dataDir, "files"));
    }

    @Override
    public File getExternalFilesDir(String type) {
        File[] dirs = getExternalFilesDirs(type);
        return dirs.length == 0 ? null : dirs[0];
    }

    @Override
    public File[] getExternalFilesDirs(String type) {
        File[] dirs = super.getExternalFilesDirs(type);
        for (int i = 0; i < dirs.length; i++) {
            if (dirs[i] != null) {
                File guestDir = new File(dirs[i], "guests/" + dataDir.getName());
                dirs[i] = guestDir.isDirectory() || guestDir.mkdirs() || guestDir.isDirectory()
                        ? guestDir : null;
            }
        }
        return dirs;
    }

    @Override
    public File getCacheDir() {
        return ensureDirectory(cacheDir);
    }

    private static File ensureDirectory(File directory) {
        try {
            Files.createDirectories(directory.toPath());
            return directory;
        } catch (IOException e) {
            throw new UncheckedIOException("cannot create " + directory, e);
        }
    }
}
