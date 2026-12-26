package gg.polymer.frontend.guest

import java.lang.reflect.Proxy

internal object GuestLicense {
    private const val CLIENT = "com.pairip.licensecheck.LicenseClient"

    fun bypass(loader: ClassLoader) {
        val client = try {
            loader.loadClass(CLIENT)
        } catch (_: ClassNotFoundException) {
            return
        }
        try {
            val executor = loader.loadClass("$CLIENT\$ImmediateTaskExecutor")
            val dropping = Proxy.newProxyInstance(loader, arrayOf(executor)) { _, _, _ -> null }
            for (name in listOf("mainThreadRunner", "stateThreadRunner", "backgroundRunner")) {
                client.getDeclaredField(name).apply { isAccessible = true }.set(null, dropping)
            }
            val licensed = loader.loadClass("$CLIENT\$LicenseCheckState").enumConstants.first { it.toString() == "FULL_CHECK_OK" }
            client.getDeclaredField("licenseCheckState").apply { isAccessible = true }.set(null, licensed)
        } catch (e: ReflectiveOperationException) {
            throw IllegalStateException("cannot bypass guest license check", e)
        }
    }
}
