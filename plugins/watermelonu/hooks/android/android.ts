import type { HookApi, HookChannel, HookInputDefinition, JavaObject } from "polymer:hook";

/**
 * Drives WatermelonU through its `NativeEmulation` and `NativeInput`. The GamePad's picture goes to screen 1,
 * and Polymer's pads, and touches on either screen, reach the emulated controllers. A request on `channel` is `{ controllers }`,
 * the emulated controller and layout of each player, or `{ paused }`; its reply is `[1]` once done, or `[0]`
 * while no title runs.
 */
export function android(hook: HookApi, channel: HookChannel | undefined, { input }: { input: HookInputDefinition }) {
    const java = hook.java!;
    const EMULATION = "info.cemu.cemu.nativeinterface.NativeEmulation";
    const INPUT = "info.cemu.cemu.nativeinterface.NativeInput";
    const TV_SCREEN = 0;
    const GAMEPAD_SCREEN = 1;
    const RGBA_8888 = 1;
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
        if (!controller || event.kind !== "control") return;
        const button = (control: number, down: boolean) => java.call(INPUT, "onOverlayButton", "(IIZ)V", controller.index, control, down);
        if (event.group === "button") {
            button(event.id, event.down);
        } else if (event.group === "axis") {
            java.call(INPUT, "onOverlayAxis", "(IIF)V", controller.index, event.id, event.value);
        }
    }, input);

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
