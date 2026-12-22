import type { HookApi, HookChannel } from "polymer:hook";

/**
 * Runs the plugin's actions through the signals of Dolphin's menu bar, which reach the same handlers as its
 * hotkeys without passing through its hotkey polling. A request is `{ action, paused? }`, naming one of the
 * plugin's actions; `paused` gives the state `pause` sets. The reply is `[1]` once Dolphin took the action, or
 * `[0]` to leave it to its hotkey.
 */
export function actions(hook: HookApi, channel?: HookChannel) {
    const HANDLED = new Uint8Array([1]);
    const UNHANDLED = new Uint8Array([0]);
    const disable = (reason: string) => {
        channel?.handle(() => UNHANDLED);
        hook.log(`${reason}; Dolphin's action hooks are disabled`);
    };
    const [widgets, gui, core] = ["Qt6Widgets.dll", "Qt6Gui.dll", "Qt6Core.dll"].map((name) => hook.module(name));
    if (!channel || hook.platform.os !== "windows" || !widgets || !gui || !core) return disable("Qt is missing");
    const symbols: Record<string, readonly [bigint, string]> = {
        topLevelWidgets: [widgets, "?topLevelWidgets@QApplication@@SA?AV?$QList@PEAVQWidget@@@@XZ"],
        widgetActions: [widgets, "?actions@QWidget@@QEBA?AV?$QList@PEAVQAction@@@@XZ"],
        menuObject: [gui, "?menuObject@QAction@@AEBAPEAVQObject@@XZ"],
        isVisible: [gui, "?isVisible@QAction@@QEBA_NXZ"],
        className: [core, "?className@QMetaObject@@QEBAPEBDXZ"],
        deallocate: [core, "?deallocate@QArrayData@@SAXPEAU1@_J1@Z"],
        instance: [core, "?instance@QCoreApplication@@SAPEAV1@XZ"],
        invokeSlot: [core, "?invokeMethodImpl@QMetaObject@@CA_NPEAVQObject@@PEAVQSlotObjectBase@QtPrivate@@W4ConnectionType@Qt@@PEAX@Z"],
        invokeNamed: [core, "?invokeMethodImpl@QMetaObject@@CA_NPEAVQObject@@PEBDW4ConnectionType@Qt@@_JPEBQEBXPEBQEBDPEBQEBVQMetaTypeInterface@QtPrivate@@@Z"],
        metaType: [core, "??0QMetaType@@QEAA@H@Z"],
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
    const META_INT = 2;
    const EMULATION_MENU = 1;

    const release = (array: bigint, unit: number) => {
        const header = hook.read(array, "pointer");
        if (header && hook.atomicAdd(header, -1) === 1) hook.call(qt.deallocate, "void", header, unit, 8);
    };
    const list = (array: bigint) => {
        const data = hook.read(array + 8n, "pointer");
        return Array.from({ length: Number(hook.read(array + 16n, "pointer")) }, (_, index) => hook.read(data + BigInt(index * 8), "pointer"));
    };
    const pointers = (getter: bigint, ...args: bigint[]) => {
        const value = hook.alloc(24);
        if (args.length) hook.call(getter, "pointer", ...args, value);
        else hook.callStruct(getter, value);
        const found = list(value);
        release(value, 8);
        hook.free(value);
        return found;
    };
    const meta = (object: bigint) => hook.call(hook.read(hook.read(object, "pointer"), "pointer"), "pointer", object);
    const className = (object: bigint) => hook.readUtf8(hook.call(qt.className, "pointer", meta(object)));
    const children = (object: bigint) => list(hook.read(object + 8n, "pointer") + 24n);
    const descendants = (object: bigint) => {
        const found: bigint[] = [];
        for (let pending = children(object); pending.length;) {
            const next = pending.shift()!;
            found.push(next);
            pending.push(...children(next));
        }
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

    const invoke = (object: bigint, name: string, ...ints: number[]) => {
        const count = ints.length + 1;
        const table = hook.alloc(count * 32);
        const [params, names, types, values] = [0, 1, 2, 3].map((column) => table + BigInt(column * count * 8));
        const typeName = hook.utf8("int");
        const method = hook.utf8(name);
        for (let index = 0; index < count * 4; index++) hook.write(table + BigInt(index * 8), "pointer", 0);
        ints.forEach((value, index) => {
            const at = BigInt((index + 1) * 8);
            hook.write(values + at, "i32", value);
            hook.write(params + at, "pointer", values + at);
            hook.write(names + at, "pointer", typeName);
            hook.call(qt.metaType, "pointer", types + at, META_INT);
        });
        const invoked = hook.call(qt.invokeNamed, "bool", object, method, DIRECT, count, params, names, types);
        [table, typeName, method].forEach((address) => hook.free(address));
        if (!invoked) throw new Error(`Dolphin's ${className(object)} has no ${name}`);
    };

    let menuBar = 0n;
    const findMenuBar = () => menuBar ||= pointers(qt.topLevelWidgets).flatMap((window) => [window, ...descendants(window)])
        .find((object) => className(object) === "MenuBar") ?? 0n;
    const paused = (bar: bigint) => {
        const emulation = hook.call(qt.menuObject, "pointer", pointers(qt.widgetActions, bar)[EMULATION_MENU]);
        const [, pause, stop] = pointers(qt.widgetActions, emulation).map((action) => hook.call(qt.isVisible, "bool", action));
        return stop && !pause;
    };

    const apply = ({ action, paused: pause }: { action: string, paused?: boolean }) => {
        const bar = findMenuBar();
        if (!bar) throw new Error("Dolphin's menu bar was not found");
        const slot = /^(save|load)_state_(\d+)$/.exec(action);
        if (slot) invoke(bar, slot[1] === "save" ? "StateSaveSlotAt" : "StateLoadSlotAt", Number(slot[2]));
        else if (action === "screenshot") invoke(bar, "Screenshot");
        else if (action !== "pause") return UNHANDLED;
        else if (pause !== false) invoke(bar, "Pause");
        else if (paused(bar)) invoke(bar, "Play");
        hook.log(`ran ${action}${action === "pause" ? ` paused=${pause !== false}` : ""}`);
        return HANDLED;
    };

    channel.handle(async (request) => {
        try {
            return await onGui(() => apply(JSON.parse(String.fromCharCode(...request))));
        } catch (error) {
            hook.log(`leaving the action to its hotkey: ${error}`);
            return UNHANDLED;
        }
    });
    hook.log("serving Dolphin actions");
}
