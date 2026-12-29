import type { HookApi, HookChannel, HookInputDefinition } from "polymer:hook";

/**
 * Drives Vita3K through the virtual controller behind its touch controls: Polymer's first pad becomes its buttons
 * and sticks, touches reach the front touchscreen through SDL, and a request on `channel` is `{ paused }`. The reply
 * is `[1]` once done, or `[0]` while no game runs. Vita3K detaches the virtual controller whenever its touch controls
 * are hidden, so detaching attaches it anew. The script starts before Vita3K loads its library, so it loads it first
 * and opens the session in a directory of its own: Vita3K takes a directory with a dot in its name, as Polymer names
 * the guest's, for a configuration file.
 */
export function android(hook: HookApi, channel: HookChannel | undefined, { input }: { input: HookInputDefinition }) {
    const java = hook.java!;
    const SDL = "org.libsdl.app.SDLActivity";
    const TOUCH_DEVICE = 1;
    const FULL = 32767;
    const PAUSED_BY_USER = 1;
    const host = java.call("android.app.Application", "getProcessName", "()Ljava/lang/String;").split(":")[0];
    const user = Math.floor(java.call("android.os.Process", "myUid", "()I") / 100_000);
    const DATA = `/storage/emulated/${user}/Android/data/${host}/files/vita3k`;
    const [DOWN, UP, MOVE] = [0, 1, 2];
    java.call("org.libsdl.app.SDL", "loadLibrary", "(Ljava/lang/String;)V", "Vita3K");
    const native = (name: string) => hook.symbol(hook.module("libVita3K.so"), `Java_org_vita3k_emulator_${name}`);
    const attach = native("overlay_InputOverlay_attachController");
    const setButton = native("overlay_InputOverlay_setButton");
    const setAxis = native("overlay_InputOverlay_setAxis");
    const setPaused = native("NativeLib_setPauseReasonEnabled");
    let touching = false;

    if (!java.native(native("NativeLib_init"), "(Ljava/lang/String;)Z", DATA)) throw new Error("Vita3K cannot open its session");

    const intercepted = hook.intercept(native("overlay_InputOverlay_detachController"), ["pointer", "pointer"], "void", ([env, overlay]) => {
        hook.call(attach, "void", env, overlay);
    });
    if (!intercepted) throw new Error("Vita3K's virtual controller cannot be intercepted");

    hook.sensors!(0);
    hook.input!((event) => {
        if (event.kind === "touch") {
            if (event.surface !== 0 || (!event.down && !touching)) return;
            const action = !event.down ? UP : touching ? MOVE : DOWN;
            touching = event.down;
            java.call(SDL, "onNativeTouch", "(IIIFFF)V", TOUCH_DEVICE, 0, action, event.x, event.y, 1);
        } else if (event.kind === "control" && event.group === "button" && event.player === 0) {
            java.native(setButton, "(IZ)V", event.id, event.down);
        } else if (event.kind === "control" && event.group === "axis" && event.player === 0) {
            java.native(setAxis, "(IS)V", event.id, Math.round(event.value * FULL));
        }
    }, input);

    channel?.handle((request) => {
        const { paused } = JSON.parse(String.fromCharCode(...request));
        return new Uint8Array([java.native(setPaused, "(IZ)Z", PAUSED_BY_USER, paused) ? 1 : 0]);
    });
}
