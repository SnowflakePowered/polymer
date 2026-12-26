import type { HookApi, HookChannel, JavaObject } from "polymer:hook";

/**
 * Drives Lemuroid through its `GLRetroView`: Polymer's pads and touches become the libretro pads and pointer, and a
 * request on `channel` names an action, `{ keys, memory }` once the game runs, `{ paused }`, `{ save }` or `{ load }`
 * with a state's path. Lemuroid writes save memory only when a game is left, so pausing writes it to `memory`. The
 * reply is `[1]` once done, or `[0]` while no game runs.
 */
export function android(hook: HookApi, channel?: HookChannel) {
    const java = hook.java!;
    const LIBRETRO = "com.swordfish.libretrodroid.LibretroDroid";
    const VIEW = "com.swordfish.libretrodroid.GLRetroView";
    /** The libretro pad's stick for each Android axis, and which half of it the axis is. */
    const STICKS: Record<number, [number, 0 | 1]> = { 0: [1, 0], 1: [1, 1], 11: [2, 0], 14: [2, 1] };
    const TRIGGERS: Record<number, number> = { 17: 104, 18: 105 };
    const OUTSIDE = -10;
    const sticks: Record<string, [number, number]> = {};
    const held: Record<string, boolean> = {};
    let keys: Record<number, number> = {};
    let memory = "";
    let view: JavaObject | null = null;

    /**
     * Lemuroid keeps games to a process of their own, and takes any process not named after its package for that one,
     * so this process takes the name, as does the application it is checked against.
     */
    const thread = java.call("android.app.ActivityThread", "currentActivityThread", "()Landroid/app/ActivityThread;");
    const application = java.call("android.app.ActivityThread", "currentApplication", "()Landroid/app/Application;");
    const names = java.call("android.text.TextUtils", "split", "(Ljava/lang/String;Ljava/lang/String;)[Ljava/lang/String;", "com.swordfish.lemuroid", ":");
    for (const owner of [
        java.field(thread, "mBoundApplication", "Landroid/app/ActivityThread$AppBindData;"),
        java.call(application, "getApplicationInfo", "()Landroid/content/pm/ApplicationInfo;"),
    ]) {
        const field = java.call(java.call(owner, "getClass", "()Ljava/lang/Class;"), "getDeclaredField", "(Ljava/lang/String;)Ljava/lang/reflect/Field;", "processName");
        java.call(field, "setAccessible", "(Z)V", true);
        java.call(field, "set", "(Ljava/lang/Object;Ljava/lang/Object;)V", owner, java.call("java.lang.reflect.Array", "get", "(Ljava/lang/Object;I)Ljava/lang/Object;", names, 0));
    }

    const find = (parent: JavaObject): JavaObject | null => {
        if (java.call(java.call(parent, "getClass", "()Ljava/lang/Class;"), "getName", "()Ljava/lang/String;") === VIEW) return parent;
        const group = java.call("java.lang.Class", "forName", "(Ljava/lang/String;)Ljava/lang/Class;", "android.view.ViewGroup");
        if (!java.call(group, "isInstance", "(Ljava/lang/Object;)Z", parent)) return null;
        for (let index = java.call(parent, "getChildCount", "()I") - 1; index >= 0; index--) {
            const found = find(java.call(parent, "getChildAt", "(I)Landroid/view/View;", index));
            if (found) return found;
        }
        return null;
    };

    const running = (): boolean => {
        if (!view) {
            const windows = java.call(java.call("android.view.WindowManagerGlobal", "getInstance", "()Landroid/view/WindowManagerGlobal;"), "getWindowViews", "()Ljava/util/ArrayList;");
            for (let index = java.call(windows, "size", "()I") - 1; index >= 0 && !view; index--) {
                view = find(java.call(windows, "get", "(I)Ljava/lang/Object;", index));
            }
        }
        return view !== null && java.field(view, "isEmulationReady", "Z");
    };

    const press = (player: number, code: number, down: boolean) =>
        java.call(view!, "sendKeyEvent", "(III)V", down ? 0 : 1, keys[code] ?? code, player);

    hook.input!((event) => {
        if (!view) return;
        if (event.kind === "touch") {
            const [x, y] = event.down ? [event.x * 2 - 1, event.y * 2 - 1] : [OUTSIDE, OUTSIDE];
            java.call(LIBRETRO, "onTouchEvent", "(FF)V", x, y);
        } else if (event.kind === "button") {
            press(event.player, event.keyCode, event.down);
        } else if (event.kind === "axis" && event.axis in STICKS) {
            const [source, half] = STICKS[event.axis];
            const stick = sticks[`${event.player}.${source}`] ??= [0, 0];
            stick[half] = event.value;
            java.call(view, "sendMotionEvent", "(IFFI)V", source, stick[0], stick[1], event.player);
        } else if (event.kind === "axis" && event.axis in TRIGGERS) {
            const code = TRIGGERS[event.axis];
            const down = event.value > 0.5;
            const trigger = `${event.player}.${code}`;
            if (held[trigger] !== down) press(event.player, code, held[trigger] = down);
        }
    });

    const path = (name: string): JavaObject => java.call(
        java.call("java.nio.file.Paths", "get", "(Ljava/net/URI;)Ljava/nio/file/Path;",
            java.call("java.net.URI", "create", "(Ljava/lang/String;)Ljava/net/URI;", "file:///")),
        "resolve", "(Ljava/lang/String;)Ljava/nio/file/Path;", name);
    const write = (name: string, bytes: JavaObject) => {
        const options = java.call("java.lang.reflect.Array", "newInstance", "(Ljava/lang/Class;I)Ljava/lang/Object;",
            java.call("java.lang.Class", "forName", "(Ljava/lang/String;)Ljava/lang/Class;", "java.nio.file.OpenOption"), 0);
        java.call("java.nio.file.Files", "write", "(Ljava/nio/file/Path;[B[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", path(name), bytes, options);
    };

    channel?.handle((request) => {
        const message = JSON.parse(String.fromCharCode(...request));
        let done = running();
        if (done && message.keys !== undefined) {
            keys = message.keys;
            memory = message.memory;
        } else if (done && message.paused !== undefined) {
            java.call(view!, "setFrameSpeed", "(I)V", message.paused ? 0 : 1);
            const saved = message.paused ? java.call(view!, "serializeSRAM", "(Z)[B", true) : null;
            if (saved && java.call("java.lang.reflect.Array", "getLength", "(Ljava/lang/Object;)I", saved) > 0) write(memory, saved);
        } else if (done && message.save !== undefined) {
            write(message.save, java.call(view!, "serializeState", "(Z)[B", true));
        } else if (done && message.load !== undefined) {
            const state = java.call("java.nio.file.Files", "readAllBytes", "(Ljava/nio/file/Path;)[B", path(message.load));
            done = java.call(view!, "unserializeState", "([BZ)Z", state, true);
        }
        return new Uint8Array([done ? 1 : 0]);
    });
}
