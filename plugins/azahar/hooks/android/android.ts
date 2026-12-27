import type { HookApi, HookChannel, HookInputDefinition } from "polymer:hook";

/**
 * Drives Azahar's Android build through its `NativeLibrary`: Polymer's pads become its 3DS buttons, circle pad
 * and C-stick, and the plugin's requests on `channel` run its pause and save-state calls. A request is
 * `{ action, paused? }`, naming one of the plugin's actions with the state `pause` sets, or `{ resume }`, a
 * save-state slot to load; its reply is `[1]` once done, or `[0]` while Azahar is not running yet.
 */
export function android(hook: HookApi, channel: HookChannel | undefined, { input }: { input: HookInputDefinition }) {
    const java = hook.java!;
    const NATIVE = "org.citra.citra_emu.NativeLibrary";
    const DEVICE = "Polymer";
    const sticks: Record<number, { x: number, y: number }> = {};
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
        if (event.kind !== "control" || event.player !== 0 || !java.call(native(), "isRunning", "()Z")) return;
        if (event.group === "button") {
            button(event.id, event.down);
        } else if (event.group === "stick") {
            const stick = sticks[event.id] ??= { x: 0, y: 0 };
            stick[event.component as "x" | "y"] = event.value;
            java.call(native(), "onGamePadMoveEvent", "(Ljava/lang/String;IFF)Z", DEVICE, event.id, stick.x, stick.y);
        }
    }, input);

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
