import type { HookApi, HookChannel, JavaObject } from "polymer:hook";

/**
 * Drives Snes9x EX+ through its window's input queue: Polymer's first pad becomes the keys its virtual keyboard binds,
 * and a request on `channel` names the `game` without its extension and an action, `{ paused }`, `{ save }`,
 * `{ store }` with the path to keep the saved state at, or `{ load }` with the path of one. States pass through the
 * emulator's first slot, beside the game, by its save and load shortcuts. The emulator pauses without window focus,
 * which Polymer's overlay holds, so it is told of focus by `paused` instead. The reply is `[1]` once done, or `[0]`
 * while no game runs or a state is still being written.
 */
export function android(hook: HookApi, channel?: HookChannel) {
    const java = hook.java!;
    const KEYS: Record<number, number> = {
        19: 19, 20: 20, 21: 21, 22: 22, 96: 52, 97: 54, 99: 47, 100: 29, 102: 45, 103: 51, 108: 66, 109: 62,
    };
    const ON_WINDOW_FOCUS_CHANGED = 48n;
    const CONTROL = 113;
    const SAVE = 8;
    const LOAD = 11;
    const VIRTUAL_KEYBOARD = -1;
    const SOURCE_KEYBOARD = 0x101;
    let root: JavaObject | null = null;
    let queue: bigint = 0n;
    let focused = true;
    let written = 0n;

    /** Finds the window that hands its input to native code. */
    const attached = () => {
        if (queue) return true;
        const windows = java.call("android.view.WindowManagerGlobal", "getInstance", "()Landroid/view/WindowManagerGlobal;");
        const roots = java.field(windows, "mRoots", "Ljava/util/ArrayList;");
        for (let index = java.call(roots, "size", "()I") - 1; index >= 0 && !queue; index--) {
            root = java.call(roots, "get", "(I)Ljava/lang/Object;", index);
            const input = java.field(root!, "mInputQueue", "Landroid/view/InputQueue;");
            if (!input) continue;
            const activity = java.field(root!, "mInputQueueCallback", "Landroid/view/InputQueue$Callback;");
            const slot = hook.read(java.field(activity, "mNativeHandle", "J"), "pointer") + ON_WINDOW_FOCUS_CHANGED;
            const original = hook.read(slot, "pointer");
            hook.write(slot, "pointer", hook.callback(["pointer", "i32"], "void",
                ([native]) => hook.call(original, "void", native, focused ? 1 : 0)));
            queue = java.call(input, "getNativePtr", "()J");
        }
        return queue !== 0n;
    };
    const key = (code: number, down: boolean) => {
        const now = java.call("android.os.SystemClock", "uptimeMillis", "()J");
        const event = java.call("android.view.KeyEvent", "obtain", "(JJIIIIIIIILjava/lang/String;)Landroid/view/KeyEvent;",
            now, now, down ? 0 : 1, code, 0, 0, VIRTUAL_KEYBOARD, 0, 0, SOURCE_KEYBOARD, null);
        java.call("android.view.InputQueue", "nativeSendKeyEvent", "(JLandroid/view/KeyEvent;Z)J", queue, event, false);
        java.release(event);
    };
    const press = (code: number) => {
        key(CONTROL, true);
        key(code, true);
        key(code, false);
        key(CONTROL, false);
    };

    hook.input!((event) => {
        if (event.kind === "button" && event.player === 0 && event.keyCode in KEYS && attached()) key(KEYS[event.keyCode], event.down);
    });

    const file = (name: string): JavaObject => java.call(
        java.call(java.call("java.nio.file.Paths", "get", "(Ljava/net/URI;)Ljava/nio/file/Path;",
            java.call("java.net.URI", "create", "(Ljava/lang/String;)Ljava/net/URI;", "file:///")),
        "resolve", "(Ljava/lang/String;)Ljava/nio/file/Path;", name), "toFile", "()Ljava/io/File;");
    const size = (name: string): bigint => java.call(file(name), "length", "()J");
    const copy = (from: string, to: string) => {
        const options = java.call("java.lang.reflect.Array", "newInstance", "(Ljava/lang/Class;I)Ljava/lang/Object;",
            java.call("java.lang.Class", "forName", "(Ljava/lang/String;)Ljava/lang/Class;", "java.nio.file.CopyOption"), 0);
        java.call(file(to), "delete", "()Z");
        java.call("java.nio.file.Files", "copy",
            "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/CopyOption;)Ljava/nio/file/Path;",
            java.call(file(from), "toPath", "()Ljava/nio/file/Path;"), java.call(file(to), "toPath", "()Ljava/nio/file/Path;"), options);
    };

    channel?.handle((request) => {
        const { paused, save, store, load, game } = JSON.parse(String.fromCharCode(...request));
        const slot = `${game}.00.frz`;
        let done = attached() && size(`${game}.0A.frz`) > 0n;
        if (done && save) {
            java.call(file(slot), "delete", "()Z");
            written = 0n;
            press(SAVE);
        } else if (done && store) {
            const current = size(slot);
            done = current > 0n && current === written;
            written = current;
            if (done) copy(slot, store);
        } else if (done && load) {
            copy(load, slot);
            press(LOAD);
        } else if (done) {
            focused = !paused;
            java.call(root!, "windowFocusChanged", "(Z)V", focused);
        }
        return new Uint8Array([done ? 1 : 0]);
    });
}
