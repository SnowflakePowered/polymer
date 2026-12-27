import type { HookApi, HookChannel, HookInputDefinition, JavaObject } from "polymer:hook";

/**
 * Drives Dolphin's Android build: Polymer's pads reach its `InputOverrider`, and the plugin's requests on
 * `channel` run its `NativeLibrary`. A request is `{ action, paused? }`, naming one of the plugin's actions with
 * the state `pause` sets, `{ save }` or `{ load }`, the path of a save state, or `{ resume }`, a save state to load
 * once the game runs; its reply is `[1]` once done, or `[0]` while Dolphin is not running yet.
 */
export function android(hook: HookApi, channel: HookChannel | undefined, { input }: { input: HookInputDefinition }) {
    const java = hook.java!;
    const NATIVE = "org.dolphinemu.dolphinemu.NativeLibrary";
    const OVERRIDER = "org.dolphinemu.dolphinemu.features.input.model.InputOverrider";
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
        if (event.kind !== "control" || !ready()) return;
        const remote = event.group === "wii" || event.group === "wiiPointer";
        if (remote ? event.player === 0 : event.player < PORTS) control(event.player, event.id, event.value);
    }, input);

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
