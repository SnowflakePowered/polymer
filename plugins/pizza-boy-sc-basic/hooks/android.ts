import type { HookApi, HookChannel, JavaObject } from "polymer:hook";

/**
 * Drives Pizza Boy through its `MainActivity` and engine: Polymer's first pad becomes key events, and a request on
 * `channel` names an action, `{ running }`, `{ paused }`, `{ save, native }`, `{ store, stored }` or `{ load, native, stored }`.
 * States pass through the emulator's own directory at `native`, and are kept at `stored`. The reply is `[1]` once done,
 * or `[0]` while no game runs or a state is still being written.
 */
export function android(hook: HookApi, channel?: HookChannel) {
    const java = hook.java!;
    const ACTIVITY = "it.dbtecno.pizzaboyscbasic.MainActivity";
    const FRAMEBUFFER_BINDING = 0x8ca6;
    const getInteger = hook.symbol(hook.module("libGLESv2.so"), "glGetIntegerv");
    const [EGL_DRAW, EGL_HEIGHT, EGL_WIDTH] = [0x3059, 0x3056, 0x3057];
    const [getDisplay, getSurface, querySurface] = ["eglGetCurrentDisplay", "eglGetCurrentSurface", "eglQuerySurface"].map(name => hook.symbol(hook.module("libEGL.so"), name));
    const result = hook.alloc(4);
    const extent = (attribute: number): number => {
        hook.call(querySurface, "bool", hook.call(getDisplay, "pointer"), hook.call(getSurface, "pointer", EGL_DRAW), attribute, result);
        return hook.read(result, "i32");
    };
    const HANDLER = "it.dbtecno.pizzaboyscbasic.retroachievements.HttpHandler";
    const ENGINE = "Lit/dbtecno/pizzaboyscbasic/lib/GEngine;";
    const KEYS: Record<number, number> = { 102: 98, 103: 101 };
    let main: JavaObject | null = null;
    let written = 0n;

    const activity = (): JavaObject | null => {
        if (main && !java.call(main, "isDestroyed", "()Z")) return main;
        main = null;
        const thread = java.call("android.app.ActivityThread", "currentActivityThread", "()Landroid/app/ActivityThread;");
        const records = java.field(thread, "mActivities", "Landroid/util/ArrayMap;");
        for (let index = java.call(records, "size", "()I") - 1; index >= 0 && !main; index--) {
            const candidate = java.field(java.call(records, "valueAt", "(I)Ljava/lang/Object;", index), "activity", "Landroid/app/Activity;");
            const name = java.call(java.call(candidate, "getClass", "()Ljava/lang/Class;"), "getName", "()Ljava/lang/String;");
            if (name === ACTIVITY && !java.call(candidate, "isDestroyed", "()Z")) main = candidate;
        }
        return main;
    };

    /** The game's view can be smaller than the screen it draws to, so its picture is fitted to the middle of the screen. */
    for (const library of ["libGLESv1_CM.so", "libGLESv2.so"]) hook.intercept(hook.symbol(hook.module(library), "glViewport"), ["i32", "i32", "i32", "i32"], "void", ([x, y, width, height], original) => {
        hook.call(getInteger, "void", FRAMEBUFFER_BINDING, result);
        if (hook.read(result, "i32") !== 0) return original(x, y, width, height);
        const screen = { width: extent(EGL_WIDTH), height: extent(EGL_HEIGHT) };
        const scale = Math.min(screen.width / width, screen.height / height);
        const fitted = { width: Math.round(width * scale), height: Math.round(height * scale) };
        original(Math.round((screen.width - fitted.width) / 2), Math.round((screen.height - fitted.height) / 2), fitted.width, fitted.height);
    });

    hook.input!((event) => {
        if (event.kind !== "button" || event.player !== 0 || !activity()) return;
        const now = java.call("android.os.SystemClock", "uptimeMillis", "()J");
        const key = java.call("android.view.KeyEvent", "obtain", "(JJIIIIIIIILjava/lang/String;)Landroid/view/KeyEvent;",
            now, now, event.down ? 0 : 1, KEYS[event.keyCode] ?? event.keyCode, 0, 0, -1, 0, 0, 0x401, null);
        java.call(main!, "dispatchKeyEvent", "(Landroid/view/KeyEvent;)Z", key);
        java.release(key);
    });

    const path = (name: string): JavaObject => java.call(
        java.call("java.nio.file.Paths", "get", "(Ljava/net/URI;)Ljava/nio/file/Path;",
            java.call("java.net.URI", "create", "(Ljava/lang/String;)Ljava/net/URI;", "file:///")),
        "resolve", "(Ljava/lang/String;)Ljava/nio/file/Path;", name);
    const remove = (name: string) => java.call("java.nio.file.Files", "deleteIfExists", "(Ljava/nio/file/Path;)Z", path(name));
    const size = (name: string): bigint =>
        java.call(java.call(path(name), "toFile", "()Ljava/io/File;"), "length", "()J");
    const copy = (from: string, to: string) => {
        const options = java.call("java.lang.reflect.Array", "newInstance", "(Ljava/lang/Class;I)Ljava/lang/Object;",
            java.call("java.lang.Class", "forName", "(Ljava/lang/String;)Ljava/lang/Class;", "java.nio.file.CopyOption"), 0);
        remove(to);
        java.call("java.nio.file.Files", "copy",
            "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/CopyOption;)Ljava/nio/file/Path;", path(from), path(to), options);
    };

    channel?.handle((request) => {
        const { paused, save, store, load, native, stored } = JSON.parse(String.fromCharCode(...request));
        const engine = java.field(HANDLER, "gEngine", ENGINE);
        let done = engine !== null && java.call(engine, "getCartChecksum", "()I") !== 0;
        if (done && save !== undefined) {
            remove(native);
            written = 0n;
            java.call(engine, "saveStat", "(I)V", save);
        } else if (done && store !== undefined) {
            const current = size(store);
            done = current > 0n && current === written;
            written = current;
            if (done) copy(store, stored);
        } else if (done && load !== undefined) {
            copy(stored, native);
            java.call(engine, "restoreStat", "(I)V", load);
        } else if (done && paused !== undefined) {
            java.call(engine, "engineSetPause", "(I)V", paused ? 1 : 0);
        }
        if (engine) java.release(engine);
        return new Uint8Array([done ? 1 : 0]);
    });
}
