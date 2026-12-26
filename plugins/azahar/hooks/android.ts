import type { HookApi, HookChannel } from "polymer:hook";

/**
 * Drives Azahar's Android build through its `NativeLibrary`: Polymer's pads become its 3DS buttons, circle pad
 * and C-stick, and the plugin's requests on `channel` run its pause and save-state calls. A request is
 * `{ action, paused? }`, naming one of the plugin's actions with the state `pause` sets, or `{ resume }`, a
 * save-state slot to load; its reply is `[1]` once done, or `[0]` while Azahar is not running yet.
 */
export function android(hook: HookApi, channel?: HookChannel) {
    const java = hook.java!;
    const NATIVE = "org.citra.citra_emu.NativeLibrary";
    const DEVICE = "Polymer";
    const BUTTONS: Record<number, number> = {
        96: 700, 97: 701, 99: 702, 100: 703, 108: 704, 109: 705, 104: 707, 105: 708,
        19: 709, 20: 710, 21: 711, 22: 712, 102: 773, 103: 774,
    };
    /** Each stick's 3DS control, by the Android axis of its horizontal then vertical half. */
    const STICKS: Record<number, [number, "x" | "y"]> = { 0: [713, "x"], 1: [713, "y"], 11: [714, "x"], 14: [714, "y"] };
    const TRIGGERS: Record<number, number> = { 17: 707, 18: 708 };
    const sticks: Record<number, { x: number, y: number }> = { 713: { x: 0, y: 0 }, 714: { x: 0, y: 0 } };
    const held: Record<number, boolean> = {};
    let library: { handle: number } | null = null;
    let paused = false;

    const native = () => library ??= java.field(NATIVE, "INSTANCE", "Lorg/citra/citra_emu/NativeLibrary;");
    const button = (code: number, down: boolean) => java.call(native(), "onGamePadEvent", "(Ljava/lang/String;II)Z", DEVICE, code, down ? 1 : 0);

    native();
    const driver = hook.symbol(hook.module("libcitra-android.so"), "adrenotools_open_libvulkan");
    if (driver) {
        const open = hook.symbol(hook.module("libdl.so"), "dlopen");
        const system = hook.utf8("libvulkan.so");
        hook.intercept(driver, ["i32", "i32", "pointer", "pointer", "pointer", "pointer", "pointer", "pointer"], "pointer", ([flags, features]) =>
            features === 0 ? hook.call(open, "pointer", system, flags) : hook.next);
    }

    hook.sensors!(0);
    hook.input!((event) => {
        if (event.kind === "key" || event.kind === "touch" || event.player !== 0 || !java.call(native(), "isRunning", "()Z")) return;
        if (event.kind === "button" && event.keyCode in BUTTONS) {
            button(BUTTONS[event.keyCode], event.down);
        } else if (event.kind === "axis" && event.axis in STICKS) {
            const [code, half] = STICKS[event.axis];
            sticks[code][half] = event.value;
            java.call(native(), "onGamePadMoveEvent", "(Ljava/lang/String;IFF)Z", DEVICE, code, sticks[code].x, -sticks[code].y);
        } else if (event.kind === "axis" && event.axis in TRIGGERS) {
            const code = TRIGGERS[event.axis];
            const down = event.value > 0.5;
            if (held[code] !== down) button(code, held[code] = down);
        }
    });

    channel?.handle((request) => {
        const message = JSON.parse(String.fromCharCode(...request));
        if (message.resume !== undefined) {
            if (!java.call(native(), "isRunning", "()Z")) return new Uint8Array([0]);
            java.call(native(), "loadState", "(I)V", message.resume);
            return new Uint8Array([1]);
        }
        const { action } = message;
        const slot = /^(save|load)_state_(\d+)$/.exec(action);
        if (slot) {
            java.call(native(), slot[1] === "save" ? "saveState" : "loadState", "(I)V", Number(slot[2]));
        } else if (action === "pause") {
            const pause = message.paused ?? !paused;
            if (pause !== paused) java.call(native(), pause ? "pauseEmulation" : "unPauseEmulation", "()V");
            paused = pause;
        } else {
            throw new Error(`Azahar on Android has no '${action}' action`);
        }
    });
}
