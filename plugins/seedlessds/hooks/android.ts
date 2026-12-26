import type { HookApi, HookChannel } from "polymer:hook";

/**
 * Drives SeedlessDS through its `SeedlessCore`: Polymer's first pad and touches on the bottom screen become its
 * input, and a request on `channel` names an action, `{ paused }`, `{ save }` or `{ load }` with a slot, or
 * `{ saved }`, which asks whether the last state is written. The reply is `[1]` once done, `[0]` otherwise.
 */
export function android(hook: HookApi, channel?: HookChannel) {
    const java = hook.java!;
    const NATIVE = "com.seedlessds.core.SeedlessCore";
    const BUTTONS: Record<number, number> = {
        19: 0x1, 20: 0x2, 21: 0x4, 22: 0x8, 96: 0x10, 97: 0x20, 99: 0x40, 100: 0x80, 102: 0x100, 103: 0x200, 108: 0x400, 109: 0x800,
    };
    const TOUCHED = 1 << 31;
    /** The smallest height, in dp, at which SeedlessDS stacks its screens on a landscape display. */
    const STACKED_HEIGHT = 480;
    let buttons = 0;
    let touch = 0;
    let bottom: { x: number, y: number, width: number, height: number } | null = null;

    const measure = () => {
        const resources = java.call("android.content.res.Resources", "getSystem", "()Landroid/content/res/Resources;");
        const metrics = java.call(resources, "getDisplayMetrics", "()Landroid/util/DisplayMetrics;");
        const width = java.field(metrics, "widthPixels", "I");
        const height = java.field(metrics, "heightPixels", "I");
        const stacked = height >= width || height >= STACKED_HEIGHT * java.field(metrics, "density", "F");
        const screen = Math.min(stacked ? width : width / 2, (stacked ? height / 2 : height) * 4 / 3);
        return {
            x: stacked ? (width - screen) / 2 / width : 0.5,
            y: stacked ? screen * 0.75 / height : (height - screen * 0.75) / 2 / height,
            width: screen / width,
            height: screen * 0.75 / height,
        };
    };
    const clamp = (value: number, limit: number) => Math.min(limit - 1, Math.max(0, Math.floor(value * limit)));

    hook.input!((event) => {
        if (event.kind === "button" && event.player === 0 && event.keyCode in BUTTONS) {
            buttons = event.down ? buttons | BUTTONS[event.keyCode] : buttons & ~BUTTONS[event.keyCode];
        } else if (event.kind === "touch" && event.surface === 0) {
            bottom ??= measure();
            const x = (event.x - bottom.x) / bottom.width;
            const y = (event.y - bottom.y) / bottom.height;
            if (event.down && !(buttons & TOUCHED) && (x < 0 || x >= 1 || y < 0 || y >= 1)) return;
            buttons = event.down ? buttons | TOUCHED : buttons & ~TOUCHED;
            touch = event.down ? clamp(x, 256) << 16 | clamp(y, 192) : 0;
        } else {
            return;
        }
        java.call(NATIVE, "input", "(III)V", buttons, touch, 0);
    });

    channel?.handle((request) => {
        const { paused, save, saved, load } = JSON.parse(String.fromCharCode(...request));
        let done = true;
        if (save !== undefined) done = java.call(NATIVE, "stateSave", "(IZ)Z", save, false);
        else if (saved) done = !java.call(NATIVE, "stateSaving", "()Z");
        else if (load !== undefined) done = java.call(NATIVE, "stateLoad", "(I)Z", load);
        else java.call(NATIVE, "pause", "(I)V", paused ? 1 : 0);
        return new Uint8Array([done ? 1 : 0]);
    });
}
