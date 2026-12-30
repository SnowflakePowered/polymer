import type { HookApi, HookChannel, HookInputDefinition, JavaObject } from "polymer:hook";

/**
 * Drives ARMSX1 through its `NativeApp`: Polymer's pads become its pad buttons, and a request on `channel`
 * names an action, `{ save }` or `{ load }` with a slot, `{ paused }`, or `{ disc }` with the path to insert.
 * The reply is `[1]` once done, or `[0]` when ARMSX1 refused, as it does until the game runs.
 */
export function android(hook: HookApi, channel: HookChannel | undefined, { input }: { input: HookInputDefinition }) {
    const java = hook.java!;
    const NATIVE = "kr.co.iefriends.pcsx2.NativeApp";
    const FULL = 32767;

    const pad = (player: number, code: number, value: number) =>
        java.call(NATIVE, "setPadButtonForPort", "(IIIZ)V", player, code, Math.round(value * FULL), value > 0);

    hook.input!((event) => {
        if (event.kind !== "control") return;
        pad(event.player, event.id, event.value);
    }, input);

    let backend: JavaObject | undefined;
    const pads: JavaObject[] = [];
    const polling = hook.pollRumble?.(2, players => {
        if (!players.length || !java.call(NATIVE, "hasActiveVM", "()Z")) return [];
        if (!backend) {
            const lab: JavaObject | null = java.call(NATIVE, "psxLabBackend", "()Ldev/psxlab/ArmSxBackend;");
            if (!lab) return [];
            const states = java.field(lab, "pads", "[Ldev/psxlab/core/PadState;");
            for (let port = 0; port < 2; port++) {
                pads.push(java.call("java.lang.reflect.Array", "get", "(Ljava/lang/Object;I)Ljava/lang/Object;", states, port));
            }
            java.release(states);
            backend = lab;
        }
        if (java.call(backend, "blocked", "()Z") || !java.field(NATIVE, "sRumbleEnabled", "Z")) return [];
        const levels = [0, 0];
        for (const player of players) {
            const large = java.field(pads[player], "largeMotor", "I");
            const small = java.field(pads[player], "smallMotor", "I");
            levels[player] = (large << 8) | (small ? 255 : 0);
        }
        return levels;
    });
    if (!polling) hook.log("ARMSX1 rumble unavailable");

    channel?.handle((request) => {
        const { save, load, paused, disc } = JSON.parse(String.fromCharCode(...request));
        let done = java.call(NATIVE, "hasActiveVM", "()Z");
        if (done && save !== undefined) done = java.call(NATIVE, "saveStateToSlot", "(I)Z", save);
        else if (done && load !== undefined) done = java.call(NATIVE, "loadStateFromSlot", "(I)Z", load);
        else if (done && disc !== undefined) done = java.call(NATIVE, "changeDisc", "(Ljava/lang/String;)Z", disc);
        else if (done) java.call(NATIVE, "setPresentationSuspended", "(Z)V", paused);
        return new Uint8Array([done ? 1 : 0]);
    });
}
