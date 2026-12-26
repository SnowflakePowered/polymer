package gg.polymer.frontend.plugin

import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.util.zip.ZipFile

class PluginPackage private constructor(
    private val apkPath: String,
    private val splitPaths: List<String>,
    val nativeLibraryDir: String,
    val libraryPath: String,
) {
    val apk: File get() = File(apkPath)

    /** The directory holding the APKs and extracted libraries, which every library the package loads lies under. */
    val directory: String get() = apk.canonicalFile.parent!!

    val splits: Array<String>? get() = splitPaths.takeIf { it.isNotEmpty() }?.toTypedArray()

    val classPath: String get() = (listOf(apkPath) + splitPaths).joinToString(File.pathSeparator)

    fun json(): JSONObject = JSONObject()
        .put("apk", apkPath)
        .put("splits", JSONArray(splitPaths))
        .put("nativeLibraryDir", nativeLibraryDir)
        .put("libraryPath", libraryPath)

    fun manifest(pm: PackageManager): PluginManifest {
        val flags = PackageManager.GET_ACTIVITIES or PackageManager.GET_PROVIDERS or PackageManager.GET_META_DATA
        return PluginManifest(pm.getPackageArchiveInfo(apkPath, flags) ?: throw IOException("cannot parse $apkPath"))
    }

    companion object {
        private const val APK = "base.apk"

        private val ABI get() = Build.SUPPORTED_64_BIT_ABIS[0]

        /**
         * The installed package whose base APK is [apk], loaded in place with its splits, or else
         * [apk] staged as [id].
         */
        fun of(context: Context, id: String, apk: File): PluginPackage {
            val pm = context.packageManager
            val archive = pm.getPackageArchiveInfo(apk.path, 0)
            if (archive != null) {
                try {
                    if (pm.getApplicationInfo(archive.packageName, 0).sourceDir == apk.path) {
                        return installed(pm, archive.packageName)
                    }
                } catch (_: PackageManager.NameNotFoundException) {
                }
            }
            return stage(context, id, apk)
        }

        fun stage(context: Context, id: String, source: File): PluginPackage {
            val dir = File(context.filesDir, "plugins/$id")
            val apk = File(dir, APK)
            val libraries = File(dir, "lib")
            val plugin = PluginPackage(apk.path, emptyList(), libraries.path, libraries.path)
            if (!source.isFile) {
                if (apk.isFile) {
                    return plugin
                }
                throw FileNotFoundException(source.path)
            }
            if (apk.isFile && apk.length() == source.length() && apk.lastModified() == source.lastModified()) {
                return plugin
            }
            copy(source, dir, apk)
            extractLibraries(apk, libraries)
            return plugin
        }

        fun installed(pm: PackageManager, packageName: String): PluginPackage {
            val info = pm.getApplicationInfo(packageName, 0)
            val splits = info.splitSourceDirs?.toList().orEmpty()
            val libraryPath = listOf(info.nativeLibraryDir) + (listOf(info.sourceDir) + splits).map { "$it!/lib/$ABI" }
            return PluginPackage(info.sourceDir, splits, info.nativeLibraryDir, libraryPath.joinToString(File.pathSeparator))
        }

        fun parse(json: JSONObject): PluginPackage {
            val splits = json.getJSONArray("splits")
            return PluginPackage(
                json.getString("apk"),
                List(splits.length(), splits::getString),
                json.getString("nativeLibraryDir"),
                json.getString("libraryPath"),
            )
        }

        private fun copy(source: File, dir: File, apk: File) {
            val staging = File(dir, "$APK.tmp")
            if (!dir.isDirectory && !dir.mkdirs()) {
                throw IOException("cannot create $dir")
            }
            Files.copy(source.toPath(), staging.toPath(), StandardCopyOption.REPLACE_EXISTING)
            if (!staging.setLastModified(source.lastModified()) || !staging.setReadOnly()) {
                throw IOException("cannot seal $staging")
            }
            Files.move(staging.toPath(), apk.toPath(), StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE)
        }

        /** Replaces the libraries in [libraries] with [apk]'s, so none of a package staged here before stays on its path. */
        private fun extractLibraries(apk: File, libraries: File) {
            val prefix = "lib/$ABI/"
            libraries.listFiles()?.forEach {
                if (!it.delete()) {
                    throw IOException("cannot delete $it")
                }
            }
            if (!libraries.isDirectory && !libraries.mkdirs()) {
                throw IOException("cannot create $libraries")
            }
            ZipFile(apk).use { zip ->
                for (entry in zip.entries()) {
                    val name = entry.name
                    if (!name.startsWith(prefix) || !name.endsWith(".so") || name.indexOf('/', prefix.length) >= 0) {
                        continue
                    }
                    zip.getInputStream(entry).use {
                        Files.copy(it, File(libraries, name.removePrefix(prefix)).toPath(), StandardCopyOption.REPLACE_EXISTING)
                    }
                }
            }
        }
    }
}
