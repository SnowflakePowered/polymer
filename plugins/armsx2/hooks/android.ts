import type { HookApi, HookChannel } from "polymer:hook";

/**
 * Drives ARMSX2 through its `NativeApp`: Polymer's pads become its pad buttons, and a request on `channel`
 * names an action: `{ save }` with a slot, `{ load }` with a slot, `{ resume }` with a state's path, or `{ paused }`. The reply
 * is `[1]` once done, or `[0]` when ARMSX2 refused, as it does until the game runs and while the game writes to a
 * memory card.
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
    let secondPad = false;

    const active = () => java.call(NATIVE, "hasActiveVM", "()Z");
    const pad = (player: number, code: number, value: number) =>
        java.call(NATIVE, "setPadButtonForPort", "(IIIZ)V", player, code, Math.round(value * FULL), value > 0);

    hook.input!((event) => {
        if (event.kind !== "button" && event.kind !== "axis") return;
        if (event.player === 1 && !secondPad && active()) {
            secondPad = true;
            hook.thread(() => java.call(NATIVE, "enablePad2", "()V"));
        }
        if (event.kind === "button") {
            if (event.keyCode in BUTTONS) pad(event.player, BUTTONS[event.keyCode], event.down ? 1 : 0);
        } else if (event.axis in STICKS) {
            const [negative, positive] = STICKS[event.axis];
            pad(event.player, negative, Math.max(0, -event.value));
            pad(event.player, positive, Math.max(0, event.value));
        } else if (event.axis in TRIGGERS) {
            pad(event.player, TRIGGERS[event.axis], event.value);
        }
    });

    /** Loads the state at `path` from a copy named for the running game, since ARMSX2 refuses any other name. */
    const resume = (path: string) => {
        const named = java.native(hook.symbol(hook.module("libemucore.so"), `Java_${NATIVE.replaceAll(".", "_")}_getGamePathSlot`), "(I)Ljava/lang/String;", 0);
        if (!named) return false;
        const root = java.call("java.nio.file.Paths", "get", "(Ljava/net/URI;)Ljava/nio/file/Path;",
            java.call("java.net.URI", "create", "(Ljava/lang/String;)Ljava/net/URI;", "file:///"));
        const source = java.call(root, "resolve", "(Ljava/lang/String;)Ljava/nio/file/Path;", path);
        const target = java.call(source, "resolveSibling", "(Ljava/lang/String;)Ljava/nio/file/Path;", named.slice(named.lastIndexOf("/") + 1));
        const options = java.call("java.lang.reflect.Array", "newInstance", "(Ljava/lang/Class;I)Ljava/lang/Object;",
            java.call("java.lang.Class", "forName", "(Ljava/lang/String;)Ljava/lang/Class;", "java.nio.file.CopyOption"), 0);
        java.call("java.nio.file.Files", "deleteIfExists", "(Ljava/nio/file/Path;)Z", target);
        java.call("java.nio.file.Files", "copy", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/CopyOption;)Ljava/nio/file/Path;", source, target, options);
        return java.call(NATIVE, "loadStateFromFile", "(Ljava/lang/String;)I", java.call(target, "toString", "()Ljava/lang/String;")) === 1;
    };

    channel?.handle((request) => {
        const { save, load, resume: state, paused } = JSON.parse(String.fromCharCode(...request));
        let done = active();
        if (done && save !== undefined) done = java.call(NATIVE, "saveStateToSlot", "(I)Z", save);
        else if (done && state !== undefined) done = resume(state);
        else if (done && load !== undefined) done = java.call(NATIVE, "loadStateFromSlot", "(I)Z", load);
        else if (done) java.call(NATIVE, "setAppBackgrounded", "(Z)V", paused);
        return new Uint8Array([done ? 1 : 0]);
    });
}
