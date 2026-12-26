import type { HookApi, HookChannel } from "polymer:hook";

/**
 * Runs the plugin's actions through the actions of DuckStation's main window, found by their names in its
 * UI file, without passing through its hotkeys. Its save-state and disc menus fill as they are about to show,
 * so a state or disc action shows its menu to Qt first. A request is `{ action, paused?, discs? }`, naming one
 * of the plugin's actions or `disc_N`; `paused` gives the state `pause` sets, and `discs` how many discs the
 * disc menu must list. The reply is `[1]` once DuckStation took the action, or `[0]` to leave it to its hotkey.
 */
export function actions(hook: HookApi, channel?: HookChannel) {
    const HANDLED = new Uint8Array([1]);
    const UNHANDLED = new Uint8Array([0]);
    const disable = (reason: string) => {
        channel?.handle(() => UNHANDLED);
        hook.log(`${reason}; DuckStation's action hooks are disabled`);
    };
    const [widgets, gui, core, kernel32] = ["Qt6Widgets.dll", "Qt6Gui.dll", "Qt6Core.dll", "kernel32.dll"].map((name) => hook.module(name));
    if (!channel || hook.platform.os !== "windows" || !widgets || !gui || !core || !kernel32) return disable("Qt is missing");
    const symbols: Record<string, readonly [bigint, string]> = {
        topLevelWidgets: [widgets, "?topLevelWidgets@QApplication@@SA?AV?$QList@PEAVQWidget@@@@XZ"],
        widgetActions: [widgets, "?actions@QWidget@@QEBA?AV?$QList@PEAVQAction@@@@XZ"],
        isChecked: [gui, "?isChecked@QAction@@QEBA_NXZ"],
        isSeparator: [gui, "?isSeparator@QAction@@QEBA_NXZ"],
        activate: [gui, "?activate@QAction@@QEAAXW4ActionEvent@1@@Z"],
        objectName: [core, "?objectName@QObject@@QEBA?AVQString@@XZ"],
        deallocate: [core, "?deallocate@QArrayData@@SAXPEAU1@_J1@Z"],
        instance: [core, "?instance@QCoreApplication@@SAPEAV1@XZ"],
        invokeSlot: [core, "?invokeMethodImpl@QMetaObject@@CA_NPEAVQObject@@PEAVQSlotObjectBase@QtPrivate@@W4ConnectionType@Qt@@PEAX@Z"],
        invokeNamed: [core, "?invokeMethodImpl@QMetaObject@@CA_NPEAVQObject@@PEBDW4ConnectionType@Qt@@_JPEBQEBXPEBQEBDPEBQEBVQMetaTypeInterface@QtPrivate@@@Z"],
        sleep: [kernel32, "Sleep"],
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
    const TRIGGER = 0;
    /** Where each menu's first game slot sits: after "Save To File..." and a separator, or after "Load From File...", "Undo Load State" and a separator. */
    const MENUS = { save: { name: "menuSaveState", separator: 1 }, load: { name: "menuLoadState", separator: 2 } };
    /** The disc menu's separator follows "From File...", "From Device...", "From Game List..." and "Remove Disc". */
    const DISC_SEPARATOR = 4;
    const DISC_POLLS = 200;
    const DISC_POLL_MS = 10;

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

    const named = new Map<string, bigint>();
    const find = (name: string) => {
        if (!named.has(name)) {
            const found = pointers(qt.topLevelWidgets).flatMap((window) => [window, ...descendants(window)])
                .find((object) => objectName(object) === name);
            if (!found) throw new Error(`DuckStation's ${name} was not found`);
            named.set(name, found);
        }
        return named.get(name)!;
    };
    const showMenu = (menu: bigint) => {
        const table = hook.alloc(24);
        const signal = hook.utf8("aboutToShow");
        for (let index = 0; index < 3; index++) hook.write(table + BigInt(index * 8), "pointer", 0);
        const shown = hook.call(qt.invokeNamed, "bool", menu, signal, DIRECT, 1, table, table + 8n, table + 16n);
        hook.free(table);
        hook.free(signal);
        if (!shown) throw new Error("DuckStation's menu did not fill");
    };
    const slotAction = (operation: keyof typeof MENUS, slot: number) => {
        const { name, separator } = MENUS[operation];
        const menu = find(name);
        showMenu(menu);
        const entries = pointers(qt.widgetActions, menu);
        const action = entries[separator + slot];
        if (!hook.call(qt.isSeparator, "bool", entries[separator]) || !action || hook.call(qt.isSeparator, "bool", action)) {
            throw new Error(`DuckStation's ${name} has no game slot ${slot}`);
        }
        return action;
    };

    /** The disc menu lists the discs only after a round trip through DuckStation's core thread. */
    const discAction = async (disc: number, discs: number) => {
        const menu = await onGui(() => {
            const found = find("menuChangeDisc");
            showMenu(found);
            return found;
        });
        for (let poll = 0; poll < DISC_POLLS; poll++) {
            const entries = await onGui(() => pointers(qt.widgetActions, menu));
            if (entries.length === DISC_SEPARATOR + 1 + discs && await onGui(() => hook.call(qt.isSeparator, "bool", entries[DISC_SEPARATOR]))) {
                return entries[DISC_SEPARATOR + 1 + disc];
            }
            hook.call(qt.sleep, "void", DISC_POLL_MS);
        }
        throw new Error(`DuckStation's disc menu did not list ${discs} discs`);
    };
    const changeDisc = async (disc: number, discs?: number) => {
        if (!discs || disc >= discs) return UNHANDLED;
        const entry = await discAction(disc, discs);
        await onGui(() => {
            if (!hook.call(qt.isChecked, "bool", entry)) hook.call(qt.activate, "void", entry, TRIGGER);
        });
        hook.log(`ran disc_${disc}`);
        return HANDLED;
    };

    const apply = ({ action, paused }: { action: string, paused?: boolean }) => {
        const slot = /^(save|load)_state_(\d+)$/.exec(action);
        if (slot) {
            hook.call(qt.activate, "void", slotAction(slot[1] as keyof typeof MENUS, Number(slot[2])), TRIGGER);
        } else if (action === "pause") {
            const pause = find("actionPause");
            if (hook.call(qt.isChecked, "bool", pause) !== (paused !== false)) hook.call(qt.activate, "void", pause, TRIGGER);
        } else {
            return UNHANDLED;
        }
        hook.log(`ran ${action}${action === "pause" ? ` paused=${paused !== false}` : ""}`);
        return HANDLED;
    };

    channel.handle(async (request) => {
        try {
            const parsed = JSON.parse(String.fromCharCode(...request));
            const disc = /^disc_(\d+)$/.exec(parsed.action);
            if (disc) return await changeDisc(Number(disc[1]), parsed.discs);
            return await onGui(() => apply(parsed));
        } catch (error) {
            hook.log(`leaving the action to its hotkey: ${error}`);
            return UNHANDLED;
        }
    });
    hook.log("serving DuckStation actions");
}
