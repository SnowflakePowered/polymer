package gg.polymer.frontend.guest

import android.app.Activity
import android.app.AppComponentFactory
import android.app.Application
import android.content.Intent
import android.content.pm.ApplicationInfo

class GuestComponentFactory : AppComponentFactory() {
    private var runtime: GuestRuntime? = null

    override fun instantiateClassLoader(cl: ClassLoader, aInfo: ApplicationInfo): ClassLoader {
        val slot = GuestSlot.forProcess(aInfo) ?: return cl
        return GuestRuntime(slot).also { runtime = it }.classLoader(cl)
    }

    override fun instantiateApplication(cl: ClassLoader, className: String): Application {
        val runtime = runtime ?: return super.instantiateApplication(cl, className)
        runtime.shimPackageManager()
        runtime.bypassLicenseCheck(cl)
        val instrumentation = GuestInstrumentation.current()
        return super.instantiateApplication(cl, runtime.applicationClass ?: className).also { runtime.attach(it, instrumentation) }
    }

    override fun instantiateActivity(cl: ClassLoader, className: String, intent: Intent?): Activity {
        val guestClass = intent?.takeIf { runtime != null }?.apply { setExtrasClassLoader(cl) }?.getStringExtra(GuestSlot.EXTRA_ACTIVITY)
        runtime?.activity = guestClass
        return super.instantiateActivity(cl, guestClass ?: className, intent)
    }
}
