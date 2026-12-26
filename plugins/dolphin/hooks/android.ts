import type { HookApi, HookChannel, JavaObject } from "polymer:hook";

/**
 * Drives Dolphin's Android build: Polymer's pads reach its `InputOverrider`, and the plugin's requests on
 * `channel` run its `NativeLibrary`. A request is `{ action, paused? }`, naming one of the plugin's actions with
 * the state `pause` sets, `{ save }` or `{ load }`, the path of a save state, or `{ resume }`, a save state to load
 * once the game runs; its reply is `[1]` once done, or `[0]` while Dolphin is not running yet.
 */
export function android(hook: HookApi, channel?: HookChannel) {
    const java = hook.java!;
    const NATIVE = "org.dolphinemu.dolphinemu.NativeLibrary";
    const OVERRIDER = "org.dolphinemu.dolphinemu.features.input.model.InputOverrider";
    const WIIMOTE: Record<number, number> = { 96: 18, 97: 19, 99: 20, 100: 21, 108: 22, 109: 23, 19: 25, 20: 26, 21: 27, 22: 28 };
    const GAMECUBE: Record<number, number> = { 96: 0, 99: 1, 97: 2, 100: 3, 103: 4, 108: 5, 19: 6, 20: 7, 21: 8, 22: 9 };
    const GAMECUBE_AXES: Record<number, number> = { 0: 14, 1: 15, 11: 16, 14: 17, 17: 12, 18: 13 };
    const GAMECUBE_TRIGGERS: Record<number, number> = { 17: 10, 18: 11 };
    const POINTER_X = 29;
    const POINTER_Y = 30;
    const PORTS = 4;
    let overrider: JavaObject | null = null;

    const running = () => java.call(NATIVE, "IsRunning", "()Z") as boolean;
    // The release build strips the Java declarations of the state functions, but their JNI functions remain.
    const native = (name: string, signature: string, ...args: (number | boolean | string)[]) => {
        const symbol = hook.symbol(hook.module("libmain.so"), `Java_org_dolphinemu_dolphinemu_NativeLibrary_${name}`);
        if (!symbol) throw new Error(`Dolphin's ${name} is not loaded`);
        java.native(symbol, signature, ...args);
    };
    const control = (port: number, id: number, value: number) => java.call(overrider!, "setControlState", "(IID)V", port, id, value);
    const ready = () => {
        if (overrider) return true;
        if (!running()) return false;
        overrider = java.field(OVERRIDER, "INSTANCE", "Lorg/dolphinemu/dolphinemu/features/input/model/InputOverrider;") as JavaObject;
        java.call(overrider, "registerWii", "(I)V", 0);
        for (let port = 0; port < PORTS; port++) java.call(overrider, "registerGameCube", "(I)V", port);
        return true;
    };

    hook.sensors!(0);
    hook.input!((event) => {
        if (!ready()) return;
        if (event.kind === "button") {
            const value = event.down ? 1 : 0;
            if (event.player === 0 && event.keyCode in WIIMOTE) control(0, WIIMOTE[event.keyCode], value);
            if (event.player < PORTS && event.keyCode in GAMECUBE) control(event.player, GAMECUBE[event.keyCode], value);
        } else if (event.kind === "axis") {
            if (event.player === 0 && (event.axis === 0 || event.axis === 1)) {
                control(0, event.axis === 0 ? POINTER_X : POINTER_Y, event.axis === 1 ? -event.value : event.value);
            }
            if (event.player < PORTS && event.axis in GAMECUBE_AXES) {
                const vertical = event.axis === 1 || event.axis === 14;
                control(event.player, GAMECUBE_AXES[event.axis], vertical ? -event.value : event.value);
            }
            if (event.player < PORTS && event.axis in GAMECUBE_TRIGGERS) {
                control(event.player, GAMECUBE_TRIGGERS[event.axis], event.value >= 1 ? 1 : 0);
            }
        } else if (event.kind === "pointer" && event.player === 0) {
            control(0, POINTER_X, event.x);
            control(0, POINTER_Y, event.y);
        }
    });

    channel?.handle((request) => {
        const message = JSON.parse(decodeURIComponent(escape(String.fromCharCode(...request))));
        if (message.resume) {
            if (!java.call(NATIVE, "IsRunningAndUnpaused", "()Z")) return new Uint8Array([0]);
            native("LoadStateAs", "(Ljava/lang/String;)V", message.resume);
            return new Uint8Array([1]);
        }
        if (message.save) {
            native("SaveStateAs", "(Ljava/lang/String;)V", message.save);
        } else if (message.load) {
            native("LoadStateAs", "(Ljava/lang/String;)V", message.load);
        } else if (message.action === "pause") {
            const running = java.call(NATIVE, "IsRunningAndUnpaused", "()Z") as boolean;
            const pause = message.paused ?? running;
            if (pause && running) java.call(NATIVE, "PauseEmulation", "(Z)V", false);
            else if (!pause && !running) java.call(NATIVE, "UnPauseEmulation", "()V");
        } else if (message.action === "screenshot") {
            java.call(NATIVE, "SaveScreenShot", "()V");
        } else {
            throw new Error(`Dolphin on Android has no '${message.action}' action`);
        }
        return new Uint8Array([1]);
    });
}
