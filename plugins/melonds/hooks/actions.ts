import type { HookApi, HookChannel } from "polymer:hook";

/**
 * Runs the plugin's save-state actions through the menu actions of melonDS's main window, without passing through
 * its keyboard shortcuts. melonDS links Qt statically and exports none of it, so the script finds the window
 * through its vtable and reads Qt objects through the tables moc generates. A request is `{ action }`, naming
 * `save_state_N` or `load_state_N`; the reply is `[1]` once melonDS took the action, or `[0]` to leave it to its
 * hotkey.
 */
export function actions(hook: HookApi, channel?: HookChannel) {
    const HANDLED = new Uint8Array([1]);
    const UNHANDLED = new Uint8Array([0]);
    const disable = (reason: string) => {
        channel?.handle(() => UNHANDLED);
        hook.log(`${reason}; melonDS's action hooks are disabled`);
    };
    const user32 = hook.module("user32.dll");
    const setTimer = user32 && hook.symbol(user32, "SetTimer");
    if (!channel || hook.platform.os !== "windows" || !setTimer) return disable("user32 is missing");
    const [vtable] = hook.vtables(hook.module(), "10MainWindow").filter(({ offset }) => offset === 0);
    if (!vtable) return disable("melonDS's MainWindow vtable was not found");

    const EVENT_SLOT = 5n;
    const STRINGDATA = 16n;
    const DATA = 24n;
    const STATIC_METACALL = 32n;
    const INVOKE_METHOD = 0;
    const READ_PROPERTY = 1;
    const METHOD_SIZE = 6;
    const PROPERTY_SIZE = 5;
    const MENUS = { save: "Save state", load: "Load state" };

    const word = (address: bigint, index: number) => hook.read(address + BigInt(index * 4), "u32");
    const meta = (object: bigint) => hook.call(hook.read(hook.read(object, "pointer"), "pointer"), "pointer", object);
    const string = (stringdata: bigint, index: number) =>
        hook.readUtf8(stringdata + BigInt(word(stringdata, index * 2)), word(stringdata, index * 2 + 1));
    const tables = (object: bigint) => {
        const metaObject = meta(object);
        const stringdata = hook.read(metaObject + STRINGDATA, "pointer");
        const data = hook.read(metaObject + DATA, "pointer");
        return { metaObject, stringdata, data, className: string(stringdata, word(data, 1)) };
    };
    const localIndex = (object: bigint, kind: "method" | "property", name: string) => {
        const { stringdata, data } = tables(object);
        const [count, start, size] = kind === "method" ? [word(data, 4), word(data, 5), METHOD_SIZE] : [word(data, 6), word(data, 7), PROPERTY_SIZE];
        const index = Array.from({ length: count }, (_, at) => at).find((at) => string(stringdata, word(data, start + at * size)) === name);
        if (index === undefined) throw new Error(`melonDS's ${tables(object).className} has no ${kind} ${name}`);
        return index;
    };
    const metacall = (object: bigint, call: number, index: number, argument: bigint) => {
        const argv = hook.alloc(8);
        hook.write(argv, "pointer", argument);
        hook.call(hook.read(tables(object).metaObject + STATIC_METACALL, "pointer"), "void", object, call, index, argv);
        hook.free(argv);
    };
    /** Reads a QString property; the string it copies stays allocated, since Qt's allocator is not exported. */
    const text = (object: bigint, property: string) => {
        const value = hook.alloc(24);
        for (const offset of [0n, 8n, 16n]) hook.write(value + offset, "pointer", 0);
        metacall(object, READ_PROPERTY, localIndex(object, "property", property), value);
        const found = hook.readUtf16(hook.read(value + 8n, "pointer"), Number(hook.read(value + 16n, "pointer")));
        hook.free(value);
        return found;
    };
    const children = (object: bigint) => {
        const list = hook.read(object + 8n, "pointer") + 24n;
        const data = hook.read(list + 8n, "pointer");
        return Array.from({ length: Number(hook.read(list + 16n, "pointer")) }, (_, index) => hook.read(data + BigInt(index * 8), "pointer"));
    };
    const descendants = (object: bigint) => {
        const found: bigint[] = [];
        for (let pending = children(object); pending.length;) {
            const next = pending.shift()!;
            found.push(next);
            pending.push(...children(next));
        }
        return found;
    };

    let mainWindow = 0n;
    const slots = new Map<string, bigint>();
    const slotAction = (operation: keyof typeof MENUS, slot: number) => {
        const key = `${operation}${slot}`;
        if (!slots.has(key)) {
            const menu = descendants(mainWindow)
                .find((object) => tables(object).className === "QMenu" && text(object, "title") === MENUS[operation]);
            const action = menu && children(menu)
                .find((object) => tables(object).className === "QAction" && text(object, "text") === String(slot));
            if (!action) return 0n;
            slots.set(key, action);
        }
        return slots.get(key)!;
    };
    const apply = (action: string) => {
        const slot = /^(save|load)_state_(\d+)$/.exec(action);
        const target = slot && mainWindow ? slotAction(slot[1] as keyof typeof MENUS, Number(slot[2])) : 0n;
        if (!target) return UNHANDLED;
        metacall(target, INVOKE_METHOD, localIndex(target, "method", "trigger"), 0n);
        hook.log(`ran ${action}`);
        return HANDLED;
    };

    const queue: { action: string, resolve: (reply: Uint8Array) => void }[] = [];
    const timer = hook.callback(["pointer", "u32", "pointer", "u32"], "void", () => {
        const next = queue.shift();
        if (!next) return;
        try {
            next.resolve(apply(next.action));
        } catch (error) {
            hook.log(`leaving the action to its hotkey: ${error}`);
            next.resolve(UNHANDLED);
        }
    });
    if (!timer) return disable("the timer callback is unavailable");
    const patched = hook.patch(vtable.address + EVENT_SLOT * 8n, ["pointer", "pointer"], "bool", ([window]) => {
        if (!mainWindow) {
            mainWindow = window;
            hook.call(setTimer, "pointer", 0, 0, 50, timer);
        }
        return hook.next;
    });

    channel.handle((request) => {
        const { action } = JSON.parse(String.fromCharCode(...request)) as { action: string };
        if (!mainWindow) return UNHANDLED;
        return new Promise<Uint8Array>((resolve) => queue.push({ action, resolve }));
    });
    hook.log(`serving melonDS save-state actions: ${patched}`);
}
