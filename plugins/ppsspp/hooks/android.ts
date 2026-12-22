import type { HookApi } from "polymer:hook";

/**
 * Delivers Polymer's pads, and the keys of the plugin's hotkeys, through `NativeApp`, PPSSPP's Android input
 * entry points, which run PPSSPP's own key bindings and hotkeys.
 */
export function android(hook: HookApi) {
    const java = hook.java!;
    const APP = "org.ppsspp.ppsspp.NativeApp";
    const PAD = 10;
    const KEYBOARD = 1;

    const key = (device: number, keyCode: number, down: boolean) => down
        ? java.call(APP, "keyDown", "(IIZ)Z", device, keyCode, false)
        : java.call(APP, "keyUp", "(II)Z", device, keyCode);

    hook.input!((event) => {
        if (event.kind === "button") {
            key(PAD + event.player, event.keyCode, event.down);
        } else if (event.kind === "key" && event.keyCode) {
            key(KEYBOARD, event.keyCode, event.down);
        } else if (event.kind === "axis") {
            java.call(APP, "joystickAxis", "(I[I[FI)V", PAD + event.player, [event.axis], [event.value], 1);
        }
    });
}
