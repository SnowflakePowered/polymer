import type { HookApi, HookChannel, HookInputDefinition } from "polymer:hook";

/**
 * Drives DuckStation's Android build through its `NativeLibrary`: Polymer's pads become its pad binds, and
 * the plugin's requests on `channel`, each `{ action, paused?, path? }` naming one of the plugin's actions with
 * the state `pause` sets, or `disc_N` with the path of the disc to insert, run its pause, reset, save-state and
 * disc calls.
 */
export function android(hook: HookApi, channel: HookChannel | undefined, { input }: { input: HookInputDefinition }) {
    const java = hook.java!;
    const NATIVE = "com.github.stenzek.duckstation.NativeLibrary";

    const pad = (player: number, bind: number, value: number) => java.call(NATIVE, "setPadValue", "(IIF)V", player, bind, value);

    hook.input!((event) => {
        if (event.kind !== "control") return;
        if (!java.call(NATIVE, "isSystemValid", "()Z")) return;
        pad(event.player, event.id, event.value);
    }, input);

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
