package gg.polymer.plugin;

import android.content.Context;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.os.Build;

import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.Enumeration;
import java.util.List;
import java.util.Properties;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

public final class PluginPackage {
    private static final String APK = "base.apk";
    private static final String KEY_APK = "plugin.apk";
    private static final String KEY_SPLITS = "plugin.splits";
    private static final String KEY_NATIVE_LIBRARY_DIR = "plugin.nativeLibraryDir";
    private static final String KEY_LIBRARY_PATH = "plugin.libraryPath";

    private final String apk;
    private final List<String> splits;
    private final String nativeLibraryDir;
    private final String libraryPath;

    private PluginPackage(String apk, List<String> splits, String nativeLibraryDir, String libraryPath) {
        this.apk = apk;
        this.splits = splits;
        this.nativeLibraryDir = nativeLibraryDir;
        this.libraryPath = libraryPath;
    }

    /**
     * The installed package whose base APK is {@code apk}, loaded in place with its splits, or else
     * {@code apk} staged as {@code id}.
     */
    public static PluginPackage of(Context context, String id, File apk) throws IOException {
        PackageManager pm = context.getPackageManager();
        PackageInfo archive = pm.getPackageArchiveInfo(apk.getPath(), 0);
        if (archive != null) {
            try {
                if (pm.getApplicationInfo(archive.packageName, 0).sourceDir.equals(apk.getPath())) {
                    return installed(pm, archive.packageName);
                }
            } catch (PackageManager.NameNotFoundException ignored) {
            }
        }
        return stage(context, id, apk);
    }

    public static PluginPackage stage(Context context, String id, File source) throws IOException {
        File dir = new File(context.getFilesDir(), "plugins/" + id);
        File apk = new File(dir, APK);
        File libraries = new File(dir, "lib");
        PluginPackage plugin = new PluginPackage(apk.getPath(), List.of(), libraries.getPath(), libraries.getPath());
        if (!source.isFile()) {
            if (apk.isFile()) {
                return plugin;
            }
            throw new FileNotFoundException(source.getPath());
        }
        if (apk.isFile() && apk.length() == source.length() && apk.lastModified() == source.lastModified()) {
            return plugin;
        }
        copy(source, dir, apk);
        extractLibraries(apk, libraries);
        return plugin;
    }

    public static PluginPackage installed(PackageManager pm, String packageName) throws PackageManager.NameNotFoundException {
        ApplicationInfo info = pm.getApplicationInfo(packageName, 0);
        List<String> splits = info.splitSourceDirs == null ? List.of() : List.of(info.splitSourceDirs);
        String abi = Build.SUPPORTED_64_BIT_ABIS[0];
        List<String> libraryPath = new ArrayList<>();
        libraryPath.add(info.nativeLibraryDir);
        libraryPath.add(info.sourceDir + "!/lib/" + abi);
        for (String split : splits) {
            libraryPath.add(split + "!/lib/" + abi);
        }
        return new PluginPackage(info.sourceDir, splits, info.nativeLibraryDir, String.join(File.pathSeparator, libraryPath));
    }

    public static PluginPackage load(Properties properties) {
        String splits = properties.getProperty(KEY_SPLITS, "");
        return new PluginPackage(
                properties.getProperty(KEY_APK),
                splits.isEmpty() ? List.of() : List.of(splits.split(File.pathSeparator)),
                properties.getProperty(KEY_NATIVE_LIBRARY_DIR),
                properties.getProperty(KEY_LIBRARY_PATH));
    }

    public void store(Properties properties) {
        properties.setProperty(KEY_APK, apk);
        properties.setProperty(KEY_SPLITS, String.join(File.pathSeparator, splits));
        properties.setProperty(KEY_NATIVE_LIBRARY_DIR, nativeLibraryDir);
        properties.setProperty(KEY_LIBRARY_PATH, libraryPath);
    }

    public File apk() {
        return new File(apk);
    }

    /** The directory holding the APKs and extracted libraries, which every library the package loads lies under. */
    public String directory() throws IOException {
        return apk().getCanonicalFile().getParent();
    }

    public String[] splits() {
        return splits.isEmpty() ? null : splits.toArray(new String[0]);
    }

    public String classPath() {
        List<String> paths = new ArrayList<>(splits.size() + 1);
        paths.add(apk);
        paths.addAll(splits);
        return String.join(File.pathSeparator, paths);
    }

    public String nativeLibraryDir() {
        return nativeLibraryDir;
    }

    public String libraryPath() {
        return libraryPath;
    }

    public PluginManifest manifest(PackageManager pm) throws IOException {
        PackageInfo info = pm.getPackageArchiveInfo(apk, PackageManager.GET_ACTIVITIES);
        if (info == null) {
            throw new IOException("cannot parse " + apk);
        }
        return new PluginManifest(info);
    }

    private static void copy(File source, File dir, File apk) throws IOException {
        File staging = new File(dir, APK + ".tmp");
        if (!dir.isDirectory() && !dir.mkdirs()) {
            throw new IOException("cannot create " + dir);
        }
        Files.copy(source.toPath(), staging.toPath(), StandardCopyOption.REPLACE_EXISTING);
        if (!staging.setLastModified(source.lastModified()) || !staging.setReadOnly()) {
            throw new IOException("cannot seal " + staging);
        }
        Files.move(staging.toPath(), apk.toPath(), StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE);
    }

    private static void extractLibraries(File apk, File libraries) throws IOException {
        String prefix = "lib/" + Build.SUPPORTED_64_BIT_ABIS[0] + "/";
        if (!libraries.isDirectory() && !libraries.mkdirs()) {
            throw new IOException("cannot create " + libraries);
        }
        try (ZipFile zip = new ZipFile(apk)) {
            Enumeration<? extends ZipEntry> entries = zip.entries();
            while (entries.hasMoreElements()) {
                ZipEntry entry = entries.nextElement();
                String name = entry.getName();
                if (!name.startsWith(prefix) || !name.endsWith(".so") || name.indexOf('/', prefix.length()) >= 0) {
                    continue;
                }
                try (InputStream in = zip.getInputStream(entry)) {
                    Files.copy(in, new File(libraries, name.substring(prefix.length())).toPath(), StandardCopyOption.REPLACE_EXISTING);
                }
            }
        }
    }
}
