import type { HookApi, HookChannel } from "polymer:hook";

/**
 * Drives DuckStation's Android build through its `NativeLibrary`: Polymer's pads become its pad binds, and
 * the plugin's requests on `channel`, each `{ action, paused?, path? }` naming one of the plugin's actions with
 * the state `pause` sets, or `disc_N` with the path of the disc to insert, run its pause, reset, save-state and
 * disc calls.
 */
export function android(hook: HookApi, channel?: HookChannel) {
    const java = hook.java!;
    const NATIVE = "com.github.stenzek.duckstation.NativeLibrary";
    const BUTTONS: Record<number, number> = {
        109: 0, 106: 1, 107: 2, 108: 3, 19: 4, 22: 5, 20: 6, 21: 7,
        104: 8, 105: 9, 102: 10, 103: 11, 100: 12, 97: 13, 96: 14, 99: 15,
    };
    /** Each stick axis's half-axis binds, for its negative direction then its positive one. */
    const STICKS: Record<number, [number, number]> = { 0: [17, 18], 1: [20, 19], 11: [21, 22], 14: [24, 23] };
    const TRIGGERS: Record<number, number> = { 17: 8, 18: 9 };

    const pad = (player: number, bind: number, value: number) => java.call(NATIVE, "setPadValue", "(IIF)V", player, bind, value);

    hook.input!((event) => {
        if (!java.call(NATIVE, "isSystemValid", "()Z")) return;
        if (event.kind === "button" && event.keyCode in BUTTONS) {
            pad(event.player, BUTTONS[event.keyCode], event.down ? 1 : 0);
        } else if (event.kind === "axis" && event.axis in STICKS) {
            const [negative, positive] = STICKS[event.axis];
            pad(event.player, negative, Math.max(0, -event.value));
            pad(event.player, positive, Math.max(0, event.value));
        } else if (event.kind === "axis" && event.axis in TRIGGERS) {
            pad(event.player, TRIGGERS[event.axis], event.value);
        }
    });

    channel?.handle((request) => {
        const { action, paused, path } = JSON.parse(String.fromCharCode(...request));
        const slot = /^(save|load)_state_(\d+)$/.exec(action);
        if (slot) {
            java.call(NATIVE, slot[1] === "save" ? "saveStateSlot" : "loadStateSlot", "(ZI)V", false, Number(slot[2]));
        } else if (action === "pause") {
            java.call(NATIVE, "pauseSystem", "(Z)V", paused ?? !java.call(NATIVE, "isSystemPaused", "()Z"));
        } else if (action === "reset") {
            java.call(NATIVE, "resetSystem", "()V");
        } else if (/^disc_\d+$/.test(action)) {
            if (!java.call(NATIVE, "setMediaFilename", "(Ljava/lang/String;)Z", path)) throw new Error(`DuckStation did not insert ${path}`);
        } else {
            throw new Error(`DuckStation on Android has no '${action}' action`);
        }
    });
}
