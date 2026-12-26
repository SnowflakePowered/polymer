import type { HookApi, HookChannel, JavaObject } from "polymer:hook";

/**
 * Drives DraStic through its `DraSticJNI`: Polymer's first pad and touches on the bottom screen become its input, and
 * a request on `channel` names an action, `{ running }`, `{ paused }`, `{ save, native }`, `{ store, stored }` or
 * `{ load, native, stored }`. States pass through DraStic's own directory at `native`, and are kept at `stored`. The
 * reply is `[1]` once done, or `[0]` while no game runs or a state is still being written.
 */
export function android(hook: HookApi, channel?: HookChannel) {
    const java = hook.java!;
    const NATIVE = "com.dsemu.drastic.DraSticJNI";
    const BUTTONS: Record<number, number> = {
        19: 0x1, 20: 0x2, 21: 0x4, 22: 0x8, 96: 0x10, 97: 0x20, 99: 0x40, 100: 0x80, 102: 0x100, 103: 0x200, 108: 0x400, 109: 0x800,
    };
    const TOUCHED = 1 << 31;
    let buttons = 0;
    let touch = 0;
    let aspect = 0;

    const measure = () => {
        const resources = java.call("android.content.res.Resources", "getSystem", "()Landroid/content/res/Resources;");
        const metrics = java.call(resources, "getDisplayMetrics", "()Landroid/util/DisplayMetrics;");
        return java.field(metrics, "widthPixels", "I") / java.field(metrics, "heightPixels", "I");
    };
    const clamp = (value: number, limit: number) => Math.min(limit - 1, Math.max(0, Math.floor(value * limit)));

    hook.input!((event) => {
        if (event.kind === "button" && event.player === 0 && event.keyCode in BUTTONS) {
            buttons = event.down ? buttons | BUTTONS[event.keyCode] : buttons & ~BUTTONS[event.keyCode];
        } else if (event.kind === "touch" && event.surface === 0) {
            const x = event.x * 2 - 1;
            const y = event.y / ((aspect ||= measure()) * 0.375);
            if (event.down && !(buttons & TOUCHED) && (x < 0 || y >= 1)) return;
            buttons = event.down ? buttons | TOUCHED : buttons & ~TOUCHED;
            touch = event.down ? clamp(x, 256) << 16 | clamp(y, 192) : 0;
        } else {
            return;
        }
        java.call(NATIVE, "updateInput", "(III)V", buttons, touch, 0);
    });

    const path = (name: string): JavaObject => java.call(
        java.call("java.nio.file.Paths", "get", "(Ljava/net/URI;)Ljava/nio/file/Path;",
            java.call("java.net.URI", "create", "(Ljava/lang/String;)Ljava/net/URI;", "file:///")),
        "resolve", "(Ljava/lang/String;)Ljava/nio/file/Path;", name);
    const remove = (name: string) => java.call("java.nio.file.Files", "deleteIfExists", "(Ljava/nio/file/Path;)Z", path(name));
    const exists = (name: string): boolean =>
        java.call(java.call(path(name), "toFile", "()Ljava/io/File;"), "exists", "()Z");
    const copy = (from: string, to: string) => {
        const options = java.call("java.lang.reflect.Array", "newInstance", "(Ljava/lang/Class;I)Ljava/lang/Object;",
            java.call("java.lang.Class", "forName", "(Ljava/lang/String;)Ljava/lang/Class;", "java.nio.file.CopyOption"), 0);
        remove(to);
        java.call("java.nio.file.Files", "copy",
            "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/CopyOption;)Ljava/nio/file/Path;", path(from), path(to), options);
    };

    channel?.handle((request) => {
        const { running, paused, save, store, load, native, stored } = JSON.parse(String.fromCharCode(...request));
        let done = true;
        if (running) {
            done = (java.call(NATIVE, "getFrameInfo", "()I") & 0xffff) !== 0;
        } else if (save !== undefined) {
            remove(native);
            done = java.call(NATIVE, "saveState", "(IZ)Z", save, false);
        } else if (store !== undefined) {
            done = !java.call(NATIVE, "isSaving", "()Z") && exists(store);
            if (done) copy(store, stored);
        } else if (load !== undefined) {
            copy(stored, native);
            done = java.call(NATIVE, "loadState", "(I)Z", load);
        } else {
            java.call(NATIVE, "pauseSystem", "(I)V", paused ? 1 : 0);
        }
        return new Uint8Array([done ? 1 : 0]);
    });
}
