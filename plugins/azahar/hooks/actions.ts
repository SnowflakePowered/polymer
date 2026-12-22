import type { HookApi, HookChannel } from "polymer:hook";

/**
 * Runs the plugin's actions through the actions of Azahar's main window, found by their names in its UI file,
 * without passing through its hotkeys. Its Advance Frame action is enabled exactly while emulation runs paused,
 * so the script toggles Pause only when that state differs from the one asked for. Save-state slots are the
 * actions of its Save State and Load State menus that carry the slot as their data. A request is
 * `{ action, paused? }`, naming one of the plugin's actions; `paused` gives the state `pause` sets. `{ resume }`
 * loads the quick-save slot through Quick Load. The reply is `[1]` once Azahar took the request, or `[0]` to leave
 * it to its hotkey, or for `resume`, while Azahar is not emulating yet.
 */
export function actions(hook: HookApi, channel?: HookChannel) {
    const HANDLED = new Uint8Array([1]);
    const UNHANDLED = new Uint8Array([0]);
    const disable = (reason: string) => {
        channel?.handle(() => UNHANDLED);
        hook.log(`${reason}; Azahar's action hooks are disabled`);
    };
    const [widgets, gui, core] = ["Qt6Widgets.dll", "Qt6Gui.dll", "Qt6Core.dll"].map((name) => hook.module(name));
    if (!channel || hook.platform.os !== "windows" || !widgets || !gui || !core) return disable("Qt is missing");
    const symbols: Record<string, readonly [bigint, string]> = {
        topLevelWidgets: [widgets, "?topLevelWidgets@QApplication@@SA?AV?$QList@PEAVQWidget@@@@XZ"],
        isEnabled: [gui, "?isEnabled@QAction@@QEBA_NXZ"],
        setEnabled: [gui, "?setEnabled@QAction@@QEAAX_N@Z"],
        data: [gui, "?data@QAction@@QEBA?AVQVariant@@XZ"],
        actions: [widgets, "?actions@QWidget@@QEBA?AV?$QList@PEAVQAction@@@@XZ"],
        toUInt: [core, "?toUInt@QVariant@@QEBAIPEA_N@Z"],
        destroyVariant: [core, "??1QVariant@@QEAA@XZ"],
        activate: [gui, "?activate@QAction@@QEAAXW4ActionEvent@1@@Z"],
        objectName: [core, "?objectName@QObject@@QEBA?AVQString@@XZ"],
        deallocate: [core, "?deallocate@QArrayData@@SAXPEAU1@_J1@Z"],
        instance: [core, "?instance@QCoreApplication@@SAPEAV1@XZ"],
        invokeSlot: [core, "?invokeMethodImpl@QMetaObject@@CA_NPEAVQObject@@PEAVQSlotObjectBase@QtPrivate@@W4ConnectionType@Qt@@PEAX@Z"],
    };
    const qt: Record<string, bigint> = {};
    for (const [name, [module, symbol]] of Object.entries(symbols)) {
        qt[name] = hook.symbol(module, symbol);
        if (!qt[name]) return disable(`Qt is missing ${symbol}`);
    }

    const QUEUED = 2;
    const SLOT_DESTROY = 0;
    const SLOT_CALL = 1;
    const TRIGGER = 0;

    const release = (array: bigint, unit: number) => {
        const header = hook.read(array, "pointer");
        if (header && hook.atomicAdd(header, -1) === 1) hook.call(qt.deallocate, "void", header, unit, 8);
    };
    const list = (array: bigint) => {
        const data = hook.read(array + 8n, "pointer");
        return Array.from({ length: Number(hook.read(array + 16n, "pointer")) }, (_, index) => hook.read(data + BigInt(index * 8), "pointer"));
    };
    const topLevel = () => {
        const value = hook.alloc(24);
        hook.callStruct(qt.topLevelWidgets, value);
        const found = list(value);
        release(value, 8);
        hook.free(value);
        return found;
    };
    const objectName = (object: bigint) => {
        const value = hook.alloc(24);
        hook.call(qt.objectName, "pointer", object, value);
        const text = hook.readUtf16(hook.read(value + 8n, "pointer"), Number(hook.read(value + 16n, "pointer")));
        release(value, 2);
        hook.free(value);
        return text;
    };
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

    /** The action of `menu` whose data is `slot`. */
    const slotAction = (menu: string, slot: number) => {
        const value = hook.alloc(24);
        hook.call(qt.actions, "pointer", find(menu), value);
        const actions = list(value);
        release(value, 8);
        hook.free(value);
        const variant = hook.alloc(32);
        const ok = hook.alloc(8);
        try {
            const found = actions.find((action) => {
                hook.call(qt.data, "pointer", action, variant);
                hook.write(ok, "u32", 0);
                const data = hook.call(qt.toUInt, "u32", variant, ok);
                hook.call(qt.destroyVariant, "void", variant);
                return hook.read(ok, "bool") && data === slot;
            });
            if (!found) throw new Error(`Azahar's ${menu} has no slot ${slot}`);
            return found;
        } finally {
            hook.free(ok);
            hook.free(variant);
        }
    };
    const emulating = () => hook.call(qt.isEnabled, "bool", find("action_Pause"));

    const named = new Map<string, bigint>();
    const find = (name: string) => {
        if (!named.has(name)) {
            const found = topLevel().flatMap((window) => [window, ...descendants(window)]).find((object) => objectName(object) === name);
            if (!found) throw new Error(`Azahar's ${name} was not found`);
            named.set(name, found);
        }
        return named.get(name)!;
    };

    const apply = ({ action, paused, resume }: { action: string, paused?: boolean, resume?: number }) => {
        if (resume !== undefined) {
            if (!emulating()) return UNHANDLED;
            hook.call(qt.activate, "void", find("action_Quick_Load"), TRIGGER);
            return HANDLED;
        }
        const slot = /^(save|load)_state_(\d+)$/.exec(action);
        if (slot) {
            if (!emulating()) throw new Error("Azahar is not emulating");
            const target = slotAction(slot[1] === "save" ? "menu_Save_State" : "menu_Load_State", Number(slot[2]));
            hook.call(qt.setEnabled, "void", target, true);
            hook.call(qt.activate, "void", target, TRIGGER);
            hook.log(`ran ${action}`);
            return HANDLED;
        }
        if (action !== "pause") return UNHANDLED;
        const pause = find("action_Pause");
        if (!emulating()) throw new Error("Azahar is not emulating");
        if (hook.call(qt.isEnabled, "bool", find("action_Advance_Frame")) !== (paused !== false)) {
            hook.call(qt.activate, "void", pause, TRIGGER);
        }
        hook.log(`ran pause paused=${paused !== false}`);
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
    hook.log("serving Azahar actions");
}
