import type { HookApi, HookChannel, HookInputDefinition, JavaObject } from "polymer:hook";

/**
 * Drives Lemuroid through its `GLRetroView`: Polymer's pads and touches become the libretro pads and pointer, and a
 * request on `channel` names an action, `{ memory }` once the game runs, `{ paused }`, `{ save }` or `{ load }`
 * with a state's path. Lemuroid writes save memory only when a game is left, so pausing writes it to `memory`. The
 * reply is `[1]` once done, or `[0]` while no game runs.
 */
export function android(hook: HookApi, channel: HookChannel | undefined, { input, library }: { input: HookInputDefinition, library: string }) {
    const java = hook.java!;
    const LIBRETRO = "com.swordfish.libretrodroid.LibretroDroid";
    const VIEW = "com.swordfish.libretrodroid.GLRetroView";
    const OUTSIDE = -10;
    const sticks: Record<string, [number, number]> = {};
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
        java.call(view!, "sendKeyEvent", "(III)V", down ? 0 : 1, code, player);

    hook.input!((event) => {
        if (!view) return;
        if (event.kind === "touch") {
            const [x, y] = event.down ? [event.x * 2 - 1, event.y * 2 - 1] : [OUTSIDE, OUTSIDE];
            java.call(LIBRETRO, "onTouchEvent", "(FF)V", x, y);
        } else if (event.kind === "control" && event.group === "button") {
            press(event.player, event.id, event.down);
        } else if (event.kind === "control" && event.group === "stick") {
            const stick = sticks[`${event.player}.${event.id}`] ??= [0, 0];
            stick[event.component === "x" ? 0 : 1] = event.value;
            java.call(view, "sendMotionEvent", "(IFFI)V", event.id, stick[0], stick[1], event.player);
        }
    }, input);

    const path = (name: string): JavaObject => java.call(
        java.call("java.nio.file.Paths", "get", "(Ljava/net/URI;)Ljava/nio/file/Path;",
            java.call("java.net.URI", "create", "(Ljava/lang/String;)Ljava/net/URI;", "file:///")),
        "resolve", "(Ljava/lang/String;)Ljava/nio/file/Path;", name);
    const write = (name: string, bytes: JavaObject) => {
        const options = java.call("java.lang.reflect.Array", "newInstance", "(Ljava/lang/Class;I)Ljava/lang/Object;",
            java.call("java.lang.Class", "forName", "(Ljava/lang/String;)Ljava/lang/Class;", "java.nio.file.OpenOption"), 0);
        java.call("java.nio.file.Files", "write", "(Ljava/nio/file/Path;[B[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", path(name), bytes, options);
    };

    let avInfo = 0n;
    let size = new Uint8Array(0);
    const record = (info: bigint) => {
        if (!info) return;
        const width = hook.read(info, "u32"), height = hook.read(info + 4n, "u32");
        if (width && height && width <= 4096 && height <= 4096) size = new Uint8Array([width, width >> 8, height, height >> 8]);
    };
    const observe = () => {
        const module = hook.module(library);
        if (!module) return;
        avInfo = hook.symbol(module, "retro_get_system_av_info");
        if (avInfo) hook.intercept(avInfo, ["pointer"], "void", ([info], original) => {
            original(info);
            record(info);
        });
    };

    channel?.handle((request) => {
        if (!avInfo && (request[0] === 0 || !memory)) {
            try { observe(); } catch { avInfo = 0n; }
        }
        if (request[0] === 0) {
            if (!size.length && avInfo && running()) {
                const info = hook.alloc(40);
                if (info) {
                    try {
                        hook.call(avInfo, "void", info);
                        record(info);
                    } finally { hook.free(info); }
                }
            }
            return size;
        }
        const message = JSON.parse(String.fromCharCode(...request));
        let done = running();
        if (done && message.memory !== undefined) {
            memory = message.memory;
        } else if (done && message.paused !== undefined) {
            java.call(view!, "setFrameSpeed", "(I)V", message.paused ? 0 : 1);
            java.call(view!, "setRenderMode", "(I)V", message.paused ? 0 : 1);
            const saved = message.paused ? java.call(view!, "serializeSRAM", "(Z)[B", true) : null;
            if (saved && java.call("java.lang.reflect.Array", "getLength", "(Ljava/lang/Object;)I", saved) > 0) write(memory, saved);
        } else if (done && message.save !== undefined) {
            let bytes = java.call(view!, "serializeState", "(Z)[B", true);
            if (message.header) {
                const size = java.call("java.lang.reflect.Array", "getLength", "(Ljava/lang/Object;)I", bytes);
                const buffer = java.call("java.nio.ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", size + message.header.length);
                for (const byte of message.header) java.call(buffer, "put", "(B)Ljava/nio/ByteBuffer;", byte);
                java.call(buffer, "put", "([B)Ljava/nio/ByteBuffer;", bytes);
                bytes = java.call(buffer, "array", "()[B");
            }
            write(message.save, bytes);
        } else if (done && message.load !== undefined) {
            const state = java.call("java.nio.file.Files", "readAllBytes", "(Ljava/nio/file/Path;)[B", path(message.load));
            done = java.call(view!, "unserializeState", "([BZ)Z", state, true);
        }
        return new Uint8Array([done ? 1 : 0]);
    });
}
