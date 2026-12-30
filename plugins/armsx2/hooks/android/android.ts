import type { HookApi, HookChannel, HookInputDefinition } from "polymer:hook";

/**
 * Drives ARMSX2 through its `NativeApp`: Polymer's pads become its pad buttons, and a request on `channel`
 * names an action: `{ save }` with a slot, `{ load }` with a slot, `{ resume }` with a state's path, or `{ paused }`. The reply
 * is `[1]` once done, or `[0]` when ARMSX2 refused, as it does until the game runs and while the game writes to a
 * memory card.
 */
export function android(hook: HookApi, channel: HookChannel | undefined, { input }: { input: HookInputDefinition }) {
    const java = hook.java!;
    const NATIVE = "kr.co.iefriends.pcsx2.NativeApp";
    const FULL = 32767;
    let secondPad = false;

    const active = () => java.call(NATIVE, "hasActiveVM", "()Z");
    const pad = (player: number, code: number, value: number) =>
        java.call(NATIVE, "setPadButtonForPort", "(IIIZ)V", player, code, Math.round(value * FULL), value > 0);

    hook.input!((event) => {
        if (event.kind !== "control") return;
        if (event.player === 1 && !secondPad && active()) {
            secondPad = true;
            hook.thread(() => java.call(NATIVE, "enablePad2", "()V"));
        }
        pad(event.player, event.id, event.value);
    }, input);

    try {
        if (!hook.rumble?.(NATIVE, "onPadRumble", 3000)) hook.log("ARMSX2 rumble unavailable");
    } catch (error) {
        hook.log(`ARMSX2 rumble unavailable: ${error}`);
    }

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
