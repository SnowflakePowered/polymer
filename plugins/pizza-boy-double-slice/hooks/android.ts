import type { HookApi, HookChannel, JavaObject } from "polymer:hook";

/**
 * Drives Pizza Boy Double Slice through its `MainActivity`: Polymer's first pad becomes key events, and a request on
 * `channel` names an action, `{ running }`, `{ paused }`, `{ save, native }`, `{ store, stored }` or
 * `{ load, native, stored }`. States pass through the emulator's own directory at `native`, and are kept at `stored`.
 * The reply is `[1]` once done, or `[0]` while no game runs or a state is still being written.
 *
 * The emulator draws each DS screen to a view of its own. The bottom one moves to a virtual display, and the top one is
 * told to draw both screens stacked, centred on Polymer's screen, whose lower half is the DS touch screen.
 */
export function android(hook: HookApi, channel?: HookChannel) {
    /** Pizza Boy puts A on the bottom face button and B on the right one. */
    const KEYS: Record<number, number> = { 96: 97, 97: 96, 99: 100, 100: 99 };
    const java = hook.java!;
    const ACTIVITY = "com.pizzaemulators.pbds.MainActivity";
    const BOTTOM = { width: 1024, height: 768, density: 160 };
    const PRESENTATION = 1 << 1;
    const OWN_CONTENT_ONLY = 1 << 3;
    const RGBA_8888 = 1;
    let main: JavaObject | null = null;
    const STACKED_ASPECT = 256 / 384;
    const FRAMEBUFFER_BINDING = 0x8ca6;
    const getInteger = hook.symbol(hook.module("libGLESv2.so"), "glGetIntegerv");
    const [EGL_DRAW, EGL_HEIGHT, EGL_WIDTH] = [0x3059, 0x3056, 0x3057];
    const [getDisplay, getSurface, querySurface] = ["eglGetCurrentDisplay", "eglGetCurrentSurface", "eglQuerySurface"].map(name => hook.symbol(hook.module("libEGL.so"), name));
    const result = hook.alloc(4);
    const extent = (attribute: number): number => {
        hook.call(querySurface, "bool", hook.call(getDisplay, "pointer"), hook.call(getSurface, "pointer", EGL_DRAW), attribute, result);
        return hook.read(result, "i32");
    };
    let display: JavaObject | null = null;
    let stacked = false;
    let covered = 1;
    let written = 0n;
    hook.sensors!(0);

    const findActivity = (): JavaObject | null => {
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

    const attachDisplay = (activity: JavaObject) => {
        if (display) return;
        const manager = java.call(activity, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", "display");
        const reader = java.call("android.media.ImageReader", "newInstance", "(IIII)Landroid/media/ImageReader;", BOTTOM.width, BOTTOM.height, RGBA_8888, 2);
        display = java.call(manager, "createVirtualDisplay",
            "(Ljava/lang/String;IIILandroid/view/Surface;I)Landroid/hardware/display/VirtualDisplay;",
            "Polymer", BOTTOM.width, BOTTOM.height, BOTTOM.density,
            java.call(reader, "getSurface", "()Landroid/view/Surface;"), PRESENTATION | OWN_CONTENT_ONLY);
    };

    const renderers = (view: JavaObject): JavaObject[] => {
        const type = java.call(view, "getClass", "()Ljava/lang/Class;");
        if (java.call(java.call(type, "getSuperclass", "()Ljava/lang/Class;"), "getName", "()Ljava/lang/String;") === "android.opengl.GLSurfaceView") return [view];
        const group = java.call("java.lang.Class", "forName", "(Ljava/lang/String;)Ljava/lang/Class;", "android.view.ViewGroup");
        if (!java.call(group, "isInstance", "(Ljava/lang/Object;)Z", view)) return [];
        return Array.from({ length: java.call(view, "getChildCount", "()I") }, (_, index) =>
            renderers(java.call(view, "getChildAt", "(I)Landroid/view/View;", index))).flat();
    };

    /**
     * Draws both screens to the view left in the activity, whose texture is only allocated anew once its scale changes.
     * Returns whether it is the only view.
     */
    const stack = (activity: JavaObject) => {
        if (stacked) return true;
        const window = java.call(activity, "getWindow", "()Landroid/view/Window;");
        const views = renderers(java.call(window, "getDecorView", "()Landroid/view/View;"));
        stacked = views.length === 1;
        if (stacked) {
            java.call(views[0], "setScreenHalf", "(I)V", 0);
            java.call(views[0], "setDoubleSizeTexture", "(Z)V", true);
        }
        return stacked;
    };

    /** Both libraries export the function, and Android's bindings use whichever they were linked to first. */
    for (const library of ["libGLESv1_CM.so", "libGLESv2.so"]) hook.intercept(hook.symbol(hook.module(library), "glViewport"), ["i32", "i32", "i32", "i32"], "void", ([x, y, width, height], original) => {
        hook.call(getInteger, "void", FRAMEBUFFER_BINDING, result);
        if (hook.read(result, "i32") !== 0 || width !== extent(EGL_WIDTH)) return original(x, y, width, height);
        const fitted = Math.round(height * STACKED_ASPECT);
        covered = fitted / width;
        original(Math.round((width - fitted) / 2), y, fitted, height);
    });

    const touch = (x: number, y: number, down: boolean) => {
        const column = Math.floor(((x - 0.5) / covered + 0.5) * 256);
        const row = Math.floor((y * 2 - 1) * 192);
        const inside = column >= 0 && column < 256 && row >= 0 && row < 192;
        java.call(main!, "jniDSSetTouch", "(III)V", inside ? column : 0, inside ? row : 192, down && inside ? 1 : 0);
    };

    hook.input!((event) => {
        if (event.kind === "touch" && event.surface === 0 && main) return touch(event.x, event.y, event.down);
        if (event.kind !== "button" || event.player !== 0 || !findActivity()) return;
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
        const activity = findActivity();
        if (activity) attachDisplay(activity);
        let done = activity !== null && stack(activity) && java.call(main!, "jniGameboyGetCartCRC32", "()I") !== 0;
        if (done && save !== undefined) {
            remove(native);
            written = 0n;
            java.call(main!, "jniGameboySaveStat", "(I)V", save);
        } else if (done && store !== undefined) {
            const current = size(store);
            done = current > 0n && current === written;
            written = current;
            if (done) copy(store, stored);
        } else if (done && load !== undefined) {
            copy(stored, native);
            java.call(main!, "jniGameboyRestoreStat", "(I)I", load);
        } else if (done && paused !== undefined) {
            java.call(main!, "jniGameboySetPause", "(B)V", paused ? 1 : 0);
        }
        return new Uint8Array([done ? 1 : 0]);
    });
}
