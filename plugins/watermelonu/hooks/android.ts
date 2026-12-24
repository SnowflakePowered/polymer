import type { HookApi, HookChannel, JavaObject } from "polymer:hook";

/**
 * Drives WatermelonU through its `NativeEmulation` and `NativeInput`. The GamePad's picture goes to screen 1,
 * and Polymer's pads, and touches on either screen, reach the emulated controllers. A request on `channel` is `{ controllers }`,
 * the emulated controller and layout of each player, or `{ paused }`; its reply is `[1]` once done, or `[0]`
 * while no title runs.
 */
export function android(hook: HookApi, channel?: HookChannel) {
    const java = hook.java!;
    const EMULATION = "info.cemu.cemu.nativeinterface.NativeEmulation";
    const INPUT = "info.cemu.cemu.nativeinterface.NativeInput";
    const TV_SCREEN = 0;
    const GAMEPAD_SCREEN = 1;
    const RGBA_8888 = 1;
    type Layout = {
        buttons: Record<number, number>,
        /** The controls of an axis's negative and positive halves. */
        sticks: Record<number, [number, number]>,
        triggers: Record<number, number>,
    };
    const REMOTE = { 96: 1, 97: 2, 108: 7, 109: 8, 110: 17, 19: 9, 20: 10, 21: 11, 22: 12 };
    const LAYOUTS: Record<string, Layout> = {
        WIIU_DRC_CONTROLLER: {
            buttons: { 97: 1, 96: 2, 100: 3, 99: 4, 102: 5, 103: 6, 108: 9, 109: 10, 19: 11, 20: 12, 21: 13, 22: 14, 106: 15, 107: 16, 110: 27 },
            sticks: { 0: [19, 20], 1: [17, 18], 11: [23, 24], 14: [21, 22] },
            triggers: { 17: 7, 18: 8 },
        },
        WIIU_PRO_CONTROLLER: {
            buttons: { 97: 1, 96: 2, 100: 3, 99: 4, 102: 5, 103: 6, 108: 9, 109: 10, 110: 11, 19: 12, 20: 13, 21: 14, 22: 15, 106: 16, 107: 17 },
            sticks: { 0: [20, 21], 1: [18, 19], 11: [24, 25], 14: [22, 23] },
            triggers: { 17: 7, 18: 8 },
        },
        WII_REMOTE_CONTROLLER: { buttons: { ...REMOTE, 99: 3, 100: 4 }, sticks: {}, triggers: {} },
        WII_REMOTE_NUNCHUCK_CONTROLLER: {
            buttons: { ...REMOTE, 102: 3, 103: 4, 100: 5, 99: 6 },
            sticks: { 11: [15, 16], 14: [13, 14] },
            triggers: {},
        },
    };
    let controllers: Record<number, { index: number, layout: string }> = {};
    let running = false;
    let touching = false;
    let width = 0;
    let height = 0;
    let reader: JavaObject | null = null;

    const before = (name: string, run: () => void) => {
        const symbol = hook.symbol(hook.module("libCemuAndroid.so"), `Java_info_cemu_cemu_nativeinterface_NativeEmulation_${name}`);
        const intercepted = symbol && hook.intercept(symbol, ["pointer", "pointer"], "void", () => {
            run();
            return hook.next;
        });
        if (!intercepted) throw new Error(`WatermelonU's ${name} cannot be intercepted`);
    };

    before("initializeRenderer", () => {
        const application = java.call("android.app.ActivityThread", "currentApplication", "()Landroid/app/Application;");
        const windows = java.call(application, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", "window");
        const metrics = java.call(windows, "getMaximumWindowMetrics", "()Landroid/view/WindowMetrics;");
        const bounds = java.call(metrics, "getBounds", "()Landroid/graphics/Rect;");
        width = java.call(bounds, "width", "()I");
        height = java.call(bounds, "height", "()I");
        reader = java.call("android.media.ImageReader", "newInstance", "(IIII)Landroid/media/ImageReader;", width, height, RGBA_8888, 2);
        const surface = java.call(reader!, "getSurface", "()Landroid/view/Surface;");
        java.call(EMULATION, "setSurfaceSize", "(IIZ)V", width, height, false);
        java.call(EMULATION, "setSurface", "(Landroid/view/Surface;Z)V", surface, false);
    });
    before("launchTitle", () => {
        running = true;
        java.call(EMULATION, "initializeSurface", "(Z)V", false);
    });

    hook.sensors!(0);
    hook.input!((event) => {
        if (!running || event.kind === "key" || event.kind === "pointer") return;
        if (event.kind === "touch") {
            if ((event.surface !== TV_SCREEN && event.surface !== GAMEPAD_SCREEN) || (!event.down && !touching)) return;
            const method = !event.down ? "onTouchUp" : touching ? "onTouchMove" : "onTouchDown";
            touching = event.down;
            java.call(INPUT, method, "(IIZ)V", Math.round(event.x * width), Math.round(event.y * height), event.surface === TV_SCREEN);
            return;
        }
        const controller = controllers[event.player];
        const layout = controller && LAYOUTS[controller.layout];
        if (!layout) return;
        const button = (control: number, down: boolean) => java.call(INPUT, "onOverlayButton", "(IIZ)V", controller.index, control, down);
        if (event.kind === "button") {
            if (event.keyCode in layout.buttons) button(layout.buttons[event.keyCode], event.down);
        } else if (event.axis in layout.sticks) {
            const [negative, positive] = layout.sticks[event.axis];
            java.call(INPUT, "onOverlayAxis", "(IIF)V", controller.index, negative, Math.max(0, -event.value));
            java.call(INPUT, "onOverlayAxis", "(IIF)V", controller.index, positive, Math.max(0, event.value));
        } else if (event.axis in layout.triggers) {
            button(layout.triggers[event.axis], event.value > 0.5);
        }
    });

    channel?.handle((request) => {
        const message = JSON.parse(String.fromCharCode(...request));
        if (message.controllers) {
            controllers = message.controllers;
        } else if (running) {
            java.call(EMULATION, message.paused ? "pauseTitle" : "resumeTitle", "()V");
        } else {
            return new Uint8Array([0]);
        }
        return new Uint8Array([1]);
    });
}
