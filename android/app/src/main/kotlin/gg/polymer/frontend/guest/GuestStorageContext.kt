package gg.polymer.frontend.guest

import android.content.ComponentName
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import java.io.File
import java.nio.file.Files

/**
 * Gives a guest component its own package name and the directories Android would give the guest's package.
 * System services still see Polymer's package, which is the one Android checks callers against.
 */
internal class GuestStorageContext private constructor(
    base: Context,
    private val guestData: File,
    private val guestCache: File,
) : ContextWrapper(base) {
    private val services by lazy { baseContext.createAttributionContext(baseContext.attributionTag) }

    override fun getPackageName(): String = guestData.name

    override fun getSystemService(name: String): Any? = services.getSystemService(name)

    /** An installed emulator's services belong to its own uid, so they are absent here, as they are for one Android has not installed. */
    override fun startService(service: Intent): ComponentName? =
        if (service.component?.packageName == packageName) null else super.startService(service)

    override fun getDataDir(): File = guestData.created()

    override fun getFilesDir(): File = File(guestData, "files").created()

    override fun getExternalFilesDir(type: String?): File? = getExternalFilesDirs(type).firstOrNull()

    override fun getExternalFilesDirs(type: String?): Array<File?> = super.getExternalFilesDirs(type).map { dir ->
        dir?.let { File(it, "guests/${guestData.name}") }?.takeIf { it.isDirectory || it.mkdirs() || it.isDirectory }
    }.toTypedArray()

    override fun getCacheDir(): File = guestCache.created()

    companion object {
        fun install(component: ContextWrapper, dataDir: File, cacheDir: File) {
            try {
                val base = ContextWrapper::class.java.getDeclaredField("mBase").apply { isAccessible = true }
                base.set(component, GuestStorageContext(base.get(component) as Context, dataDir, cacheDir))
            } catch (e: ReflectiveOperationException) {
                throw IllegalStateException("cannot install guest storage context", e)
            }
        }

        private fun File.created(): File = apply { Files.createDirectories(toPath()) }
    }
}
