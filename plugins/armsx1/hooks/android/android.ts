import type { HookApi, HookChannel, HookInputDefinition } from "polymer:hook";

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
