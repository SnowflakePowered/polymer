import type { HookApi } from "polymer:hook";

export function android(hook: HookApi) {
    const java = hook.java!;
    const windows = java.call("android.view.WindowManagerGlobal", "getInstance", "()Landroid/view/WindowManagerGlobal;");
    hook.sensors!(0);
    hook.input!((event) => {
        if (event.kind !== "button" || event.player !== 0) return;
        const views = java.call(windows, "getWindowViews", "()Ljava/util/ArrayList;");
        const count = java.call(views, "size", "()I");
        const view = count ? java.call(views, "get", "(I)Ljava/lang/Object;", count - 1) : null;
        java.release(views);
        if (!view) return;
        const root = java.call(view, "getViewRootImpl", "()Landroid/view/ViewRootImpl;");
        java.release(view);
        if (!root) return;
        const now = java.call("android.os.SystemClock", "uptimeMillis", "()J");
        const key = java.call("android.view.KeyEvent", "obtain", "(JJIIIIIIIILjava/lang/String;)Landroid/view/KeyEvent;",
            now, now, event.down ? 0 : 1, event.keyCode, 0, 0, -1, 0, 0, 0x401, null);
        java.call(root, "dispatchInputEvent", "(Landroid/view/InputEvent;)V", key);
        java.release(key);
        java.release(root);
    });
}
