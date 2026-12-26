import type { HookApi, HookChannel } from "polymer:hook";

/**
 * Drives ARMSX1 through its `NativeApp`: Polymer's pads become its pad buttons, and a request on `channel`
 * names an action, `{ save }` or `{ load }` with a slot, `{ paused }`, or `{ disc }` with the path to insert.
 * The reply is `[1]` once done, or `[0]` when ARMSX1 refused, as it does until the game runs.
 */
export function android(hook: HookApi, channel?: HookChannel) {
    const java = hook.java!;
    const NATIVE = "kr.co.iefriends.pcsx2.NativeApp";
    const FULL = 32767;
    const BUTTONS: Record<number, number> = {
        19: 19, 20: 20, 21: 21, 22: 22, 96: 96, 97: 97, 99: 99, 100: 100, 102: 102, 103: 103, 104: 104, 105: 105,
        106: 106, 107: 107, 108: 108, 109: 109, 110: 200,
    };
    /** Each stick axis's codes, for its negative direction then its positive one. */
    const STICKS: Record<number, [number, number]> = { 0: [113, 111], 1: [110, 112], 11: [123, 121], 14: [120, 122] };
    const TRIGGERS: Record<number, number> = { 17: 104, 18: 105 };

    const pad = (player: number, code: number, value: number) =>
        java.call(NATIVE, "setPadButtonForPort", "(IIIZ)V", player, code, Math.round(value * FULL), value > 0);

    hook.input!((event) => {
        if (event.kind === "button" && event.keyCode in BUTTONS) {
            pad(event.player, BUTTONS[event.keyCode], event.down ? 1 : 0);
        } else if (event.kind === "axis" && event.axis in STICKS) {
            const [negative, positive] = STICKS[event.axis];
            const [released, held] = event.value < 0 ? [positive, negative] : [negative, positive];
            pad(event.player, released, 0);
            pad(event.player, held, Math.abs(event.value));
        } else if (event.kind === "axis" && event.axis in TRIGGERS) {
            pad(event.player, TRIGGERS[event.axis], event.value > 0.5 ? 1 : 0);
        }
    });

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
