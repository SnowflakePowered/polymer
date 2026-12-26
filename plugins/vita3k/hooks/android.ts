import type { HookApi, HookChannel } from "polymer:hook";

/**
 * Drives Vita3K through the virtual controller behind its touch controls: Polymer's first pad becomes its buttons
 * and sticks, touches reach the front touchscreen through SDL, and a request on `channel` is `{ paused }`. The reply
 * is `[1]` once done, or `[0]` while no game runs. Vita3K detaches the virtual controller whenever its touch controls
 * are hidden, so detaching attaches it anew. The script starts before Vita3K loads its library, so it loads it first
 * and opens the session in a directory of its own: Vita3K takes a directory with a dot in its name, as Polymer names
 * the guest's, for a configuration file.
 */
export function android(hook: HookApi, channel?: HookChannel) {
    const java = hook.java!;
    const SDL = "org.libsdl.app.SDLActivity";
    const TOUCH_DEVICE = 1;
    const FULL = 32767;
    const PAUSED_BY_USER = 1;
    const DATA = "/storage/emulated/0/Android/data/gg.polymer.frontend/files/vita3k";
    const [DOWN, UP, MOVE] = [0, 1, 2];
    const BUTTONS: Record<number, number> = {
        96: 0, 97: 1, 99: 2, 100: 3, 109: 4, 108: 6, 106: 7, 107: 8, 102: 9, 103: 10, 19: 11, 20: 12, 21: 13, 22: 14,
    };
    const AXES: Record<number, number> = { 0: 0, 1: 1, 11: 2, 14: 3 };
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
        } else if (event.kind === "button" && event.player === 0 && event.keyCode in BUTTONS) {
            java.native(setButton, "(IZ)V", BUTTONS[event.keyCode], event.down);
        } else if (event.kind === "axis" && event.player === 0 && event.axis in AXES) {
            java.native(setAxis, "(IS)V", AXES[event.axis], Math.round(event.value * FULL));
        }
    });

    channel?.handle((request) => {
        const { paused } = JSON.parse(String.fromCharCode(...request));
        return new Uint8Array([java.native(setPaused, "(IZ)Z", PAUSED_BY_USER, paused) ? 1 : 0]);
    });
}
