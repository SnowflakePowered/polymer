package gg.polymer.guest;

import android.app.Activity;
import android.app.AppComponentFactory;
import android.app.Application;
import android.content.Intent;
import android.content.pm.ApplicationInfo;

public final class GuestComponentFactory extends AppComponentFactory {
    private GuestRuntime runtime;

    @Override
    public ClassLoader instantiateClassLoader(ClassLoader cl, ApplicationInfo aInfo) {
        GuestSlot slot = GuestSlot.forProcess(aInfo);
        if (slot == null) {
            return cl;
        }
        runtime = GuestRuntime.load(slot);
        return runtime.classLoader(cl);
    }

    @Override
    public Application instantiateApplication(ClassLoader cl, String className)
            throws InstantiationException, IllegalAccessException, ClassNotFoundException {
        if (runtime == null) {
            return super.instantiateApplication(cl, className);
        }
        String guestClass = runtime.applicationClass();
        Application application = super.instantiateApplication(cl, guestClass == null ? className : guestClass);
        runtime.attach(application);
        return application;
    }

    @Override
    public Activity instantiateActivity(ClassLoader cl, String className, Intent intent)
            throws InstantiationException, IllegalAccessException, ClassNotFoundException {
        String guestClass = runtime == null || intent == null ? null : intent.getStringExtra(GuestSlot.EXTRA_ACTIVITY);
        return super.instantiateActivity(cl, guestClass == null ? className : guestClass, intent);
    }
}
