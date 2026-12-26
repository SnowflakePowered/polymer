import type { HookApi, HookChannel } from "polymer:hook";

/** A request on `channel` names how the picture is scaled: `fit`, `integer` or `stretch`. */
export function android(hook: HookApi, channel?: HookChannel) {
    /** My Boy! puts A on the right face button and B on the bottom one. */
    const KEYS: Record<number, number> = { 96: 97, 97: 96 };
    const java = hook.java!;
    const windows = java.call("android.view.WindowManagerGlobal", "getInstance", "()Landroid/view/WindowManagerGlobal;");
    /** The pictures of the Game Boy Advance, the Game Boy and the Super Game Boy, which differ in shape. */
    const LINES = [[240, 160], [160, 144], [256, 224]];
    let scaling = "fit";
    const FRAMEBUFFER_BINDING = 0x8ca6;
    const getInteger = hook.symbol(hook.module("libGLESv2.so"), "glGetIntegerv");
    const [EGL_DRAW, EGL_HEIGHT, EGL_WIDTH] = [0x3059, 0x3056, 0x3057];
    const [getDisplay, getSurface, querySurface] = ["eglGetCurrentDisplay", "eglGetCurrentSurface", "eglQuerySurface"].map(name => hook.symbol(hook.module("libEGL.so"), name));
    const result = hook.alloc(4);
    const extent = (attribute: number): number => {
        hook.call(querySurface, "bool", hook.call(getDisplay, "pointer"), hook.call(getSurface, "pointer", EGL_DRAW), attribute, result);
        return hook.read(result, "i32");
    };
    hook.sensors!(0);

    /** The game's view can be smaller than the screen it draws to, so its picture is fitted to the middle of the screen. */
    for (const library of ["libGLESv1_CM.so", "libGLESv2.so"]) hook.intercept(hook.symbol(hook.module(library), "glViewport"), ["i32", "i32", "i32", "i32"], "void", ([x, y, width, height], original) => {
        hook.call(getInteger, "void", FRAMEBUFFER_BINDING, result);
        if (hook.read(result, "i32") !== 0) return original(x, y, width, height);
        const screen = { width: extent(EGL_WIDTH), height: extent(EGL_HEIGHT) };
        const fit = Math.min(screen.width / width, screen.height / height);
        const lines = LINES.find(([columns, rows]) => Math.abs(columns / rows - width / height) < 0.02)?.[1];
        const scale = scaling === "integer" && lines ? Math.max(1, Math.floor(height * fit / lines)) * lines / height : fit;
        const fitted = scaling === "stretch" ? screen : { width: Math.round(width * scale), height: Math.round(height * scale) };
        original(Math.round((screen.width - fitted.width) / 2), Math.round((screen.height - fitted.height) / 2), fitted.width, fitted.height);
    });

    hook.input!((event) => {
        if (event.kind !== "button" || event.player !== 0) return;
        const views = java.call(windows, "getWindowViews", "()Ljava/util/ArrayList;");
        const count = java.call(views, "size", "()I");
        const view = count ? java.call(views, "get", "(I)Ljava/lang/Object;", count - 1) : null;
        java.release(views);
        if (!view) return;
        const now = java.call("android.os.SystemClock", "uptimeMillis", "()J");
        const key = java.call("android.view.KeyEvent", "obtain", "(JJIIIIIIIILjava/lang/String;)Landroid/view/KeyEvent;",
            now, now, event.down ? 0 : 1, KEYS[event.keyCode] ?? event.keyCode, 0, 0, -1, 0, 0, 0x401, null);
        java.call(view, "dispatchKeyEvent", "(Landroid/view/KeyEvent;)Z", key);
        java.release(key);
        java.release(view);
    });

    channel?.handle((request) => {
        scaling = String.fromCharCode(...request);
        return new Uint8Array([1]);
    });
}
