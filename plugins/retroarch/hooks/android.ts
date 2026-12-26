import type { HookApi, HookChannel, JavaObject } from "polymer:hook";

/**
 * Drives RetroArch as its Android joypad driver: Polymer's pads answer the reads of its buttons and axes, bound by
 * the autoconfig profile `Polymer`, touches enter through its window, and a request on `channel` is
 * `{ paused, swapped }`, `swapped` exchanging the triggers. RetroArch pauses without window focus, which Polymer's
 * overlay holds, so it is told of focus by `paused` instead. It writes save memory only when content closes, so
 * pausing writes it first, on RetroArch's own thread, which only runs with focus. The reply is `[1]` once done, or
 * `[0]` while no game runs.
 */
export function android(hook: HookApi, channel?: HookChannel) {
    const java = hook.java!;
    const PLAYERS = 4;
    const ON_WINDOW_FOCUS_CHANGED = 48n;
    /** The driver's functions, and where a frontend that has it keeps the one that lends out the driver's own state. */
    const [BUTTON, STATE, GET_BUTTONS, AXIS, VIEW] = [24n, 32n, 40n, 48n, 144n];
    const JOYPAD_INDEX = 12n;
    /** The keycode of each libretro pad button, by its number. */
    const RETROPAD = [96, 99, 109, 108, 19, 20, 21, 22, 97, 100, 102, 103, 104, 105, 106, 107];
    const SOURCE_TOUCHSCREEN = 0x1002;
    const [DOWN, UP, MOVE] = [0, 1, 2];
    const FULL = 32767;
    /** RetroArch's axis for each Android axis. */
    const AXES: Record<number, number> = { 0: 0, 1: 1, 11: 2, 14: 3, 17: 6, 18: 7 };
    const [LEFT_TRIGGER, RIGHT_TRIGGER] = [17, 18];
    const TRIGGERS: Record<number, number> = { [LEFT_TRIGGER]: 104, [RIGHT_TRIGGER]: 105 };
    const axes = Array.from({ length: PLAYERS }, () => new Array<number>(8).fill(0));
    const keys = Array.from({ length: PLAYERS }, () => new Array<number>(8).fill(0));
    const queued: (() => void)[] = [];
    let retroarch = 0n;
    const empty = hook.utf8("");
    let ready = false;
    let focused = false;
    let swapped = false;
    let root: JavaObject | null = null;
    let activity = 0n;
    let focusChanged = 0n;
    let touchedAt: bigint | null = null;

    /** Finds the window that hands its input to RetroArch, and takes over its focus. */
    const window = () => {
        const windows = java.call("android.view.WindowManagerGlobal", "getInstance", "()Landroid/view/WindowManagerGlobal;");
        const roots = java.field(windows, "mRoots", "Ljava/util/ArrayList;");
        for (let index = java.call(roots, "size", "()I") - 1; index >= 0 && !root; index--) {
            const candidate = java.call(roots, "get", "(I)Ljava/lang/Object;", index);
            if (!java.field(candidate, "mInputQueue", "Landroid/view/InputQueue;")) continue;
            activity = java.field(java.field(candidate, "mInputQueueCallback", "Landroid/view/InputQueue$Callback;"), "mNativeHandle", "J");
            const slot = hook.read(activity, "pointer") + ON_WINDOW_FOCUS_CHANGED;
            focusChanged = hook.read(slot, "pointer");
            hook.write(slot, "pointer", hook.callback(["pointer", "i32"], "void", () => {}));
            root = candidate;
        }
        return root !== null;
    };
    const attached = () => {
        if (ready) return true;
        retroarch ||= hook.module("libretroarch-activity.so");
        if (!retroarch || !window()) return false;
        const joypad = hook.symbol(retroarch, "android_joypad");
        if (hook.symbol(retroarch, "android_input_pad_view")) hook.write(joypad + VIEW, "pointer", 0n);
        const patched = hook.patch(joypad + BUTTON, ["u32", "u32"], "i32", ([port, key]) => pressed(port, key & 0xffff) ? 1 : 0)
            && hook.patch(joypad + STATE, ["pointer"], "i32", ([info]) => {
                const port = hook.read(info + JOYPAD_INDEX, "u32") & 0xffff;
                return RETROPAD.reduce((mask, key, button) => pressed(port, key) ? mask | 1 << button : mask, 0);
            })
            && hook.patch(joypad + GET_BUTTONS, ["u32", "pointer"], "void", ([port, buttons]) => {
                for (let word = 0; word < 8; word++) hook.write(buttons + BigInt(word * 4), "u32", (keys[port]?.[word] ?? 0) >>> 0);
            })
            && hook.patch(joypad + AXIS, ["u32", "u32"], "i32", ([port, axis]) => {
                const negative = axis >>> 16;
                const value = axes[port]?.[negative === 0xffff ? axis & 0xffff : negative] ?? 0;
                return negative === 0xffff ? Math.max(value, 0) : Math.min(value, 0);
            });
        const iterated = hook.intercept(hook.symbol(retroarch, "runloop_iterate"), [], "i32", () => {
            for (const task of queued.splice(0)) task();
            return hook.next;
        });
        if (!patched || !iterated) throw new Error("RetroArch's joypad driver cannot be taken over");
        const connect = hook.symbol(retroarch, "input_autoconfigure_connect");
        const [name, driver] = [hook.utf8("Polymer"), hook.utf8("android")];
        queued.push(() => {
            for (let port = 0; port < PLAYERS; port++) hook.call(connect, "bool", name, 0, 0, driver, port, 0, 0);
        });
        return ready = true;
    };
    const pressed = (port: number, code: number) => ((keys[port]?.[code >> 5] ?? 0) >>> (code & 31) & 1) === 1;
    const press = (player: number, code: number, down: boolean) => {
        const word = code >> 5;
        const bit = 1 << (code & 31);
        keys[player][word] = down ? keys[player][word] | bit : keys[player][word] & ~bit;
    };
    const touch = (x: number, y: number, down: boolean) => {
        if (!down && touchedAt === null) return;
        const now: bigint = java.call("android.os.SystemClock", "uptimeMillis", "()J");
        const action = !down ? UP : touchedAt === null ? DOWN : MOVE;
        touchedAt ??= now;
        const view = java.call(root!, "getView", "()Landroid/view/View;");
        const event = java.call("android.view.MotionEvent", "obtain", "(JJIFFI)Landroid/view/MotionEvent;",
            touchedAt, now, action, x * java.call(view, "getWidth", "()I"), y * java.call(view, "getHeight", "()I"), 0);
        java.call(event, "setSource", "(I)V", SOURCE_TOUCHSCREEN);
        java.call(root!, "dispatchInputEvent", "(Landroid/view/InputEvent;)V", event);
        java.release(event);
        java.release(view);
        if (!down) touchedAt = null;
    };

    hook.sensors!(0, true);
    hook.input!((event) => {
        if (!attached()) return;
        if (event.kind === "touch") {
            if (event.surface === 0) touch(event.x, event.y, event.down);
        } else if (event.kind === "button" && event.player < PLAYERS) {
            press(event.player, event.keyCode, event.down);
        } else if (event.kind === "axis" && event.player < PLAYERS && event.axis in AXES) {
            const axis = swapped && event.axis in TRIGGERS ? LEFT_TRIGGER + RIGHT_TRIGGER - event.axis : event.axis;
            axes[event.player][AXES[axis]] = Math.round(event.value * FULL);
            if (axis in TRIGGERS) press(event.player, TRIGGERS[axis], event.value > 0.5);
        }
    });

    channel?.handle((request) => {
        const { paused, ...message } = JSON.parse(String.fromCharCode(...request));
        swapped = message.swapped ?? swapped;
        if (!attached()) return new Uint8Array([0]);
        const focus = () => hook.call(focusChanged, "void", activity, paused ? 0 : 1);
        if (!paused || !focused) {
            focus();
            focused = !paused;
            return new Uint8Array([1]);
        }
        focused = false;
        return new Promise<Uint8Array>((resolve) => {
            queued.push(() => {
                hook.call(hook.symbol(retroarch, "event_save_files"), "bool", true, false, empty, empty);
                focus();
                resolve(new Uint8Array([1]));
            });
        });
    });
}
