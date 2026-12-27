import type { HookApi, HookChannel, HookInputDefinition, JavaObject } from "polymer:hook";

/**
 * Drives Flycast's Android build: Polymer's pads join as Flycast gamepads through its `InputDeviceManager`, and
 * the plugin's requests on `channel` run its exported core functions. A request is `{ boot }`, the game to start
 * once Flycast has initialised, answered `[1]` when started and `[0]` before; or `{ action, paused?, path? }`,
 * naming `save_state_N`, `load_state_N`, `pause` with the state it sets, or `disc_N` with the disc to insert.
 */
export function android(hook: HookApi, channel: HookChannel | undefined, { input }: { input: HookInputDefinition }) {
    const java = hook.java!;
    const JNIDC = "com.reicast.emulator.emu.JNIdc";
    const INPUT = "com.reicast.emulator.periph.InputDeviceManager";
    const PAD = 0x504f4c00;
    const FULL_AXES = [0, 1, 11, 14];
    const HALF_AXES = [17, 18];
    const symbols = {
        save: "_Z12dc_savestatei",
        load: "_Z12dc_loadstatei",
        swap: "_Z8DiscSwapRKNSt6__ndk112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEE",
    };

    let flycast: Record<keyof typeof symbols, bigint> | null = null;
    let devices: JavaObject | null = null;
    let paused = false;
    const pads = new Set<number>();

    /** Flycast's functions, once its library has loaded and `flycast_init` has created its GUI's ImGui context. */
    const resolve = () => {
        if (flycast) return flycast;
        const library = hook.module("libflycast.so");
        if (!library) return null;
        const context = hook.symbol(library, "GImGui");
        if (!context || !hook.read(context, "pointer")) return null;
        const found = {} as Record<keyof typeof symbols, bigint>;
        for (const [name, symbol] of Object.entries(symbols) as [keyof typeof symbols, string][]) {
            found[name] = hook.symbol(library, symbol);
            if (!found[name]) throw new Error(`Flycast is missing ${symbol}`);
        }
        return flycast = found;
    };

    /** Runs `task` with the emulator stopped, as Flycast's own menu does around its state and disc calls. */
    const stopped = (task: () => void) => {
        if (paused) return task();
        java.call(JNIDC, "pause", "()V");
        try {
            task();
        } finally {
            java.call(JNIDC, "resume", "()V");
        }
    };

    /** A libc++ `std::string` in its long form holding `text`, for a call that takes one by const reference. */
    const string = (text: string, task: (address: bigint) => void) => {
        const data = hook.utf8(text);
        const value = hook.alloc(24);
        try {
            let length = 0n;
            while ((hook.read(data + length, "u32") & 0xff) !== 0) length++;
            hook.write(value, "pointer", (length + 16n) | 1n);
            hook.write(value + 8n, "pointer", length);
            hook.write(value + 16n, "pointer", data);
            task(value);
        } finally {
            hook.free(value);
            hook.free(data);
        }
    };

    hook.input!((event) => {
        if (event.kind !== "control" || !resolve()) return;
        devices ??= java.call(INPUT, "getInstance", `()L${INPUT.replaceAll(".", "/")};`) as JavaObject;
        const id = PAD + event.player;
        if (!pads.has(event.player)) {
            java.call(devices, "joystickAdded", "(ILjava/lang/String;ILjava/lang/String;[I[I)V",
                id, `Polymer Pad ${event.player + 1}`, event.player, `polymer-${event.player}`, FULL_AXES, HALF_AXES);
            pads.add(event.player);
        }
        if (event.kind === "control" && event.group === "button") {
            java.call(devices, "joystickButtonEvent", "(IIZ)Z", id, event.id, event.down);
        } else {
            java.call(devices, "joystickAxisEvent", "(III)Z", id, event.id, Math.round(event.value * 32767));
        }
    }, input);

    channel?.handle((request) => {
        const message = JSON.parse(String.fromCharCode(...request));
        const functions = resolve();
        if (message.boot !== undefined) {
            if (!functions) return new Uint8Array([0]);
            java.call(JNIDC, "setGameUri", "(Ljava/lang/String;)V", message.boot);
            return new Uint8Array([1]);
        }
        if (!functions) throw new Error("Flycast has not started");
        const { action, paused: pause, path } = message;
        const state = /^(save|load)_state_(\d+)$/.exec(action);
        if (state) {
            stopped(() => hook.call(state[1] === "save" ? functions.save : functions.load, "void", Number(state[2])));
        } else if (action === "pause") {
            if (pause === paused) return;
            java.call(JNIDC, pause ? "pause" : "resume", "()V");
            paused = pause;
        } else if (/^disc_\d+$/.test(action)) {
            stopped(() => string(path, (value) => hook.call(functions.swap, "void", value)));
        } else {
            throw new Error(`Flycast on Android has no '${action}' action`);
        }
    });
}
