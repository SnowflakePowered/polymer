import type { HookApi, HookChannel } from "polymer:hook";

/**
 * Runs the plugin's actions through the shortcuts of RPCS3's game window, without passing through the keyboard.
 * RPCS3 runs without its main window, so the script emits `activated` on the game window's `QShortcut` that its
 * default key sequence names. A request is `{ action, paused? }`: `pause` with the state `paused` asks for, or
 * `savestate`. Pause and Play share one shortcut, so the script remembers the state it last set. The reply is
 * `[1]` once RPCS3 took the action, or `[0]` when the script could not run it.
 */
export function actions(hook: HookApi, channel?: HookChannel) {
    const HANDLED = new Uint8Array([1]);
    const UNHANDLED = new Uint8Array([0]);
    const disable = (reason: string) => {
        channel?.handle(() => UNHANDLED);
        hook.log(`${reason}; RPCS3's action hooks are disabled`);
    };
    const [gui, core] = ["Qt6Gui.dll", "Qt6Core.dll"].map((name) => hook.module(name));
    if (!channel || hook.platform.os !== "windows" || !gui || !core) return disable("Qt is missing");
    const symbols: Record<string, readonly [bigint, string]> = {
        topLevelWindows: [gui, "?topLevelWindows@QGuiApplication@@SA?AV?$QList@PEAVQWindow@@@@XZ"],
        key: [gui, "?key@QShortcut@@QEBA?AVQKeySequence@@XZ"],
        keyText: [gui, "?toString@QKeySequence@@QEBA?AVQString@@W4SequenceFormat@1@@Z"],
        destroyKey: [gui, "??1QKeySequence@@QEAA@XZ"],
        className: [core, "?className@QMetaObject@@QEBAPEBDXZ"],
        deallocate: [core, "?deallocate@QArrayData@@SAXPEAU1@_J1@Z"],
        instance: [core, "?instance@QCoreApplication@@SAPEAV1@XZ"],
        invokeSlot: [core, "?invokeMethodImpl@QMetaObject@@CA_NPEAVQObject@@PEAVQSlotObjectBase@QtPrivate@@W4ConnectionType@Qt@@PEAX@Z"],
        invokeNamed: [core, "?invokeMethodImpl@QMetaObject@@CA_NPEAVQObject@@PEBDW4ConnectionType@Qt@@_JPEBQEBXPEBQEBDPEBQEBVQMetaTypeInterface@QtPrivate@@@Z"],
    };
    const qt: Record<string, bigint> = {};
    for (const [name, [module, symbol]] of Object.entries(symbols)) {
        qt[name] = hook.symbol(module, symbol);
        if (!qt[name]) return disable(`Qt is missing ${symbol}`);
    }

    const DIRECT = 1;
    const QUEUED = 2;
    const SLOT_DESTROY = 0;
    const SLOT_CALL = 1;
    const PORTABLE_TEXT = 1;
    const SHORTCUTS: Record<string, string> = { pause: "Ctrl+P", savestate: "Ctrl+S" };

    const release = (array: bigint, unit: number) => {
        const header = hook.read(array, "pointer");
        if (header && hook.atomicAdd(header, -1) === 1) hook.call(qt.deallocate, "void", header, unit, 8);
    };
    const list = (array: bigint) => {
        const data = hook.read(array + 8n, "pointer");
        return Array.from({ length: Number(hook.read(array + 16n, "pointer")) }, (_, index) => hook.read(data + BigInt(index * 8), "pointer"));
    };
    const className = (object: bigint) =>
        hook.readUtf8(hook.call(qt.className, "pointer", hook.call(hook.read(hook.read(object, "pointer"), "pointer"), "pointer", object)));
    const keyText = (shortcut: bigint) => {
        const key = hook.alloc(8);
        const text = hook.alloc(24);
        hook.call(qt.key, "pointer", shortcut, key);
        hook.call(qt.keyText, "pointer", key, text, PORTABLE_TEXT);
        const found = hook.readUtf16(hook.read(text + 8n, "pointer"), Number(hook.read(text + 16n, "pointer")));
        release(text, 2);
        hook.call(qt.destroyKey, "void", key);
        hook.free(text);
        hook.free(key);
        return found;
    };

    const tasks: (() => void)[] = [];
    const impl = hook.callback(["i32", "pointer", "pointer", "pointer", "pointer"], "void", ([which, slot]) => {
        if (which === SLOT_DESTROY) hook.free(slot);
        else if (which === SLOT_CALL) tasks.shift()?.();
    });
    if (!impl) return disable("the GUI thread callback is unavailable");
    const onGui = <T>(task: () => T) => new Promise<T>((resolve, reject) => {
        tasks.push(() => {
            try {
                resolve(task());
            } catch (error) {
                reject(error);
            }
        });
        const slot = hook.alloc(16);
        hook.write(slot, "pointer", 1);
        hook.write(slot + 8n, "pointer", impl);
        if (!hook.call(qt.invokeSlot, "bool", hook.call(qt.instance, "pointer"), slot, QUEUED, 0)) {
            tasks.pop();
            reject(new Error("Qt did not queue the action"));
        }
    });

    const shortcut = (keys: string) => {
        const windows = hook.alloc(24);
        hook.callStruct(qt.topLevelWindows, windows);
        const frame = list(windows).find((window) => className(window) === "gs_frame");
        release(windows, 8);
        hook.free(windows);
        if (!frame) throw new Error("RPCS3's game window was not found");
        const found = list(hook.read(frame + 8n, "pointer") + 24n)
            .find((child) => className(child) === "QShortcut" && keyText(child) === keys);
        if (!found) throw new Error(`RPCS3's game window has no ${keys} shortcut`);
        return found;
    };
    const activate = (keys: string) => {
        const table = hook.alloc(24);
        const signal = hook.utf8("activated");
        for (let index = 0; index < 3; index++) hook.write(table + BigInt(index * 8), "pointer", 0);
        const emitted = hook.call(qt.invokeNamed, "bool", shortcut(keys), signal, DIRECT, 1, table, table + 8n, table + 16n);
        hook.free(table);
        hook.free(signal);
        if (!emitted) throw new Error(`RPCS3 did not take its ${keys} shortcut`);
    };

    let paused = false;
    const apply = ({ action, paused: wanted }: { action: string, paused?: boolean }) => {
        const keys = SHORTCUTS[action];
        if (!keys) return UNHANDLED;
        if (action !== "pause" || paused !== (wanted !== false)) activate(keys);
        if (action === "pause") paused = wanted !== false;
        hook.log(`ran ${action}${action === "pause" ? ` paused=${paused}` : ""}`);
        return HANDLED;
    };

    channel.handle(async (request) => {
        try {
            return await onGui(() => apply(JSON.parse(String.fromCharCode(...request))));
        } catch (error) {
            hook.log(`could not run the action: ${error}`);
            return UNHANDLED;
        }
    });
    hook.log("serving RPCS3 actions");
}
