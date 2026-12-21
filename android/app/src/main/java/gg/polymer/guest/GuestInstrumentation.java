package gg.polymer.guest;

import android.app.Activity;
import android.app.Application;
import android.app.Instrumentation;
import android.content.Context;
import android.content.Intent;
import android.os.Bundle;
import android.os.IBinder;

import java.lang.reflect.Field;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;

final class GuestInstrumentation extends Instrumentation {
    private final Instrumentation base;
    private final GuestRuntime runtime;
    private final Method startFromActivity;
    private final Method startFromFragment;

    private GuestInstrumentation(Instrumentation base, GuestRuntime runtime) throws NoSuchMethodException {
        this.base = base;
        this.runtime = runtime;
        this.startFromActivity = Instrumentation.class.getMethod("execStartActivity",
                Context.class, IBinder.class, IBinder.class, Activity.class, Intent.class, int.class, Bundle.class);
        this.startFromFragment = Instrumentation.class.getMethod("execStartActivity",
                Context.class, IBinder.class, IBinder.class, String.class, Intent.class, int.class, Bundle.class);
    }

    static void install(GuestRuntime runtime) {
        try {
            Class<?> threadClass = Class.forName("android.app.ActivityThread");
            Object thread = threadClass.getMethod("currentActivityThread").invoke(null);
            Field field = threadClass.getDeclaredField("mInstrumentation");
            field.setAccessible(true);
            field.set(thread, new GuestInstrumentation((Instrumentation) field.get(thread), runtime));
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("cannot install guest instrumentation", e);
        }
    }

    @Override
    public void callApplicationOnCreate(Application app) {
        runtime.adoptIdentity(app);
        base.callApplicationOnCreate(app);
    }

    @Override
    public Activity newActivity(ClassLoader cl, String className, Intent intent)
            throws InstantiationException, IllegalAccessException, ClassNotFoundException {
        return base.newActivity(cl, className, intent);
    }

    public ActivityResult execStartActivity(Context who, IBinder contextThread, IBinder token, Activity target,
                                            Intent intent, int requestCode, Bundle options) {
        return forward(startFromActivity, who, contextThread, token, target, runtime.route(who, intent), requestCode, options);
    }

    public ActivityResult execStartActivity(Context who, IBinder contextThread, IBinder token, String target,
                                            Intent intent, int requestCode, Bundle options) {
        return forward(startFromFragment, who, contextThread, token, target, runtime.route(who, intent), requestCode, options);
    }

    private ActivityResult forward(Method method, Object... args) {
        try {
            return (ActivityResult) method.invoke(base, args);
        } catch (InvocationTargetException e) {
            if (e.getCause() instanceof RuntimeException runtimeException) {
                throw runtimeException;
            }
            throw new IllegalStateException(e.getCause());
        } catch (IllegalAccessException e) {
            throw new IllegalStateException(e);
        }
    }
}
