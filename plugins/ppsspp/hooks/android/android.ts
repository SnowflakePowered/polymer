import type { HookApi, HookChannel, HookInputDefinition } from "polymer:hook";

/**
 * Delivers Polymer's pads, and the keys of the plugin's hotkeys, through `NativeApp`, PPSSPP's Android input
 * entry points, which run PPSSPP's own key bindings and hotkeys. The plugin's requests on `channel` run PPSSPP's
 * exported save-state and core functions: a request is `{ action, paused? }`, naming `save_state_N`,
 * `load_state_N` or `pause` with the state it sets; the reply is `[1]` once PPSSPP has it, or `[0]` to leave
 * the action to its hotkeys.
 */
export function android(hook: HookApi, channel: HookChannel | undefined, { input }: { input: HookInputDefinition }) {
    const java = hook.java!;
    const APP = "org.ppsspp.ppsspp.NativeApp";
    const PAD = 10;
    const KEYBOARD = 1;

    const key = (device: number, keyCode: number, down: boolean) => down
        ? java.call(APP, "keyDown", "(IIZ)Z", device, keyCode, false)
        : java.call(APP, "keyUp", "(II)Z", device, keyCode);

    hook.sensors!(0);
    hook.input!((event) => {
        if (event.kind === "control" && event.group === "button") {
            key(PAD + event.player, event.id, event.down);
        } else if (event.kind === "key" && event.keyCode) {
            key(KEYBOARD, event.keyCode, event.down);
        } else if (event.kind === "control" && event.group === "axis") {
            java.call(APP, "joystickAxis", "(I[I[FI)V", PAD + event.player, [event.id], [event.value], 1);
        }
    }, input);

    const HANDLED = new Uint8Array([1]);
    const UNHANDLED = new Uint8Array([0]);
    const symbols: Record<string, string> = {
        saveSlot: "_ZN9SaveState8SaveSlotENSt6__ndk117basic_string_viewIcNS0_11char_traitsIcEEEEiNS0_8functionIFvNS_6StatusES4_S4_EEE",
        loadSlot: "_ZN9SaveState8LoadSlotENSt6__ndk117basic_string_viewIcNS0_11char_traitsIcEEEEiNS0_8functionIFvNS_6StatusES4_S4_EEE",
        gamePrefix: "_ZN9SaveState13GetGamePrefixERK12ParamSFOData",
        paramSFO: "g_paramSFO",
        coreBreak: "_Z10Core_Break11BreakReasonjPK13BreakpointHit",
        coreResume: "_Z11Core_Resumev",
        breakReason: "_Z19BreakReasonToString11BreakReason",
    };
    let ppsspp: Record<string, bigint> | null = null;
    /** The `BreakReason` PPSSPP's own pause uses, found by its name since its value moves between versions. */
    let uiPause = -1;
    /** Resolves PPSSPP's functions once its library has loaded. */
    const resolve = () => {
        if (ppsspp) return true;
        const library = hook.module("libppsspp_jni.so");
        if (!library) return false;
        const found: Record<string, bigint> = {};
        for (const [name, symbol] of Object.entries(symbols)) {
            found[name] = hook.symbol(library, symbol);
            if (!found[name]) throw new Error(`PPSSPP is missing ${symbol}`);
        }
        for (let reason = 0; reason < 64 && uiPause < 0; reason++) {
            const name = hook.call(found.breakReason, "pointer", reason);
            if (name && hook.readUtf8(name) === "ui.pause") uiPause = reason;
        }
        ppsspp = found;
        return true;
    };

    /**
     * Runs `operation` on the running game's slot `index`, with the game prefix PPSSPP names its states by, which
     * `GetGamePrefix` returns as a libc++ std::string; the callback passed by reference is an empty std::function.
     */
    const slot = (operation: bigint, index: number) => {
        const prefix = hook.alloc(24);
        const callback = hook.alloc(40);
        try {
            for (let offset = 0n; offset < 40n; offset += 8n) hook.write(callback + offset, "pointer", 0n);
            hook.callStruct(ppsspp!.gamePrefix, prefix, ppsspp!.paramSFO);
            const head = hook.read(prefix, "u32") & 0xff;
            const long = (head & 1) === 1;
            const length = long ? Number(hook.read(prefix + 8n, "pointer")) : head >> 1;
            const data = long ? hook.read(prefix + 16n, "pointer") : prefix + 1n;
            if (length === 0) return UNHANDLED;
            hook.call(operation, "void", data, length, index, callback);
            return HANDLED;
        } finally {
            hook.free(callback);
            hook.free(prefix);
        }
    };

    channel?.handle((request) => {
        const { action, paused } = JSON.parse(String.fromCharCode(...request));
        try {
            if (!resolve()) return UNHANDLED;
        } catch (error) {
            hook.log(`leaving the action to its hotkeys: ${error}`);
            return UNHANDLED;
        }
        const functions = ppsspp!;
        const state = /^(save|load)_state_(\d+)$/.exec(action);
        if (state) return slot(state[1] === "save" ? functions.saveSlot : functions.loadSlot, Number(state[2]));
        if (action === "pause" && uiPause >= 0) {
            if (paused) hook.call(functions.coreBreak, "void", uiPause, 0, 0);
            else hook.call(functions.coreResume, "void");
            return HANDLED;
        }
        return UNHANDLED;
    });
}
