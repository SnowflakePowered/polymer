import type { HookApi, HookChannel } from "polymer:hook";

/**
 * Runs the plugin's save-state actions through the menu commands of PPSSPP's Windows main window: one picks
 * the slot, the next saves or loads it. A request is `{ action }`, naming `save_state_N` or `load_state_N`; the
 * reply is `[1]` once PPSSPP has the commands, or `[0]` to leave the action to its hotkeys.
 */
export function actions(hook: HookApi, channel?: HookChannel) {
    const HANDLED = new Uint8Array([1]);
    const UNHANDLED = new Uint8Array([0]);
    const disable = (reason: string) => {
        channel?.handle(() => UNHANDLED);
        hook.log(`${reason}; PPSSPP's action hooks are disabled`);
    };
    const [user32, kernel32] = ["user32.dll", "kernel32.dll"].map((name) => hook.module(name));
    if (!channel || hook.platform.os !== "windows" || !user32 || !kernel32) return disable("user32 is missing");
    const win32: Record<string, bigint> = {
        findWindowEx: hook.symbol(user32, "FindWindowExW"),
        windowProcess: hook.symbol(user32, "GetWindowThreadProcessId"),
        postMessage: hook.symbol(user32, "PostMessageW"),
        currentProcess: hook.symbol(kernel32, "GetCurrentProcessId"),
    };
    const missing = Object.entries(win32).find(([, address]) => !address);
    if (missing) return disable(`user32 is missing ${missing[0]}`);

    const WM_COMMAND = 0x111;
    const ID_FILE_QUICKSAVESTATE = 40034;
    const ID_FILE_QUICKLOADSTATE = 40035;
    const ID_FILE_SAVESTATE_SLOT_BASE = 45000;
    const windowClass = hook.utf16("PPSSPPWnd");
    const processId = hook.call(win32.currentProcess, "u32");

    const mainWindow = () => {
        const owner = hook.alloc(8);
        let window = 0n;
        do {
            window = hook.call(win32.findWindowEx, "pointer", 0, window, windowClass, 0);
            hook.write(owner, "u32", 0);
            if (window) hook.call(win32.windowProcess, "u32", window, owner);
        } while (window && hook.read(owner, "u32") !== processId);
        hook.free(owner);
        if (!window) throw new Error("PPSSPP's main window was not found");
        return window;
    };
    const command = (window: bigint, id: number) => {
        if (!hook.call(win32.postMessage, "bool", window, WM_COMMAND, id, 0)) throw new Error(`PPSSPP did not take menu command ${id}`);
    };

    const apply = (action: string) => {
        const slot = /^(save|load)_state_(\d+)$/.exec(action);
        if (!slot) return UNHANDLED;
        const window = mainWindow();
        command(window, ID_FILE_SAVESTATE_SLOT_BASE + Number(slot[2]));
        command(window, slot[1] === "save" ? ID_FILE_QUICKSAVESTATE : ID_FILE_QUICKLOADSTATE);
        hook.log(`ran ${action}`);
        return HANDLED;
    };

    channel.handle((request) => {
        try {
            return apply(JSON.parse(String.fromCharCode(...request)).action);
        } catch (error) {
            hook.log(`leaving the action to its hotkeys: ${error}`);
            return UNHANDLED;
        }
    });
    hook.log("serving PPSSPP save-state actions");
}
