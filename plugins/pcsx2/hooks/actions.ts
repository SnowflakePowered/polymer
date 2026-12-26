import type { HookApi, HookChannel } from "polymer:hook";

/**
 * Runs the plugin's actions through the slots of PCSX2's `EmuThread`, which carry each call to the emulation
 * thread themselves, without passing through its hotkeys. A request is `{ action, paused? }`, naming one of the
 * plugin's actions; `paused` gives the state `pause` sets. The reply is `[1]` once PCSX2 queued the action, or
 * `[0]` to leave it to its hotkey.
 */
export function actions(hook: HookApi, channel?: HookChannel) {
    const HANDLED = new Uint8Array([1]);
    const UNHANDLED = new Uint8Array([0]);
    const disable = (reason: string) => {
        channel?.handle(() => UNHANDLED);
        hook.log(`${reason}; PCSX2's action hooks are disabled`);
    };
    const core = hook.module("Qt6Core.dll");
    if (!channel || hook.platform.os !== "windows" || !core) return disable("Qt is missing");
    const symbols: Record<string, string> = {
        start: "?start@QThread@@QEAAXW4Priority@1@@Z",
        className: "?className@QMetaObject@@QEBAPEBDXZ",
        invokeNamed: "?invokeMethodImpl@QMetaObject@@CA_NPEAVQObject@@PEBDW4ConnectionType@Qt@@_JPEBQEBXPEBQEBDPEBQEBVQMetaTypeInterface@QtPrivate@@@Z",
        metaType: "??0QMetaType@@QEAA@H@Z",
    };
    const qt: Record<string, bigint> = {};
    for (const [name, symbol] of Object.entries(symbols)) {
        qt[name] = hook.symbol(core, symbol);
        if (!qt[name]) return disable(`Qt is missing ${symbol}`);
    }

    const QUEUED = 2;
    const META_TYPES = { bool: 1, int: 2 };
    type Argument = readonly [keyof typeof META_TYPES, number | boolean];

    const meta = (object: bigint) => hook.call(hook.read(hook.read(object, "pointer"), "pointer"), "pointer", object);
    const className = (object: bigint) => hook.readUtf8(hook.call(qt.className, "pointer", meta(object)));

    const invoke = (object: bigint, name: string, ...args: Argument[]) => {
        const count = args.length + 1;
        const table = hook.alloc(count * 32);
        const [params, names, types, values] = [0, 1, 2, 3].map((column) => table + BigInt(column * count * 8));
        const strings = [name, ...args.map(([type]) => type)].map((text) => hook.utf8(text));
        for (let index = 0; index < count * 4; index++) hook.write(table + BigInt(index * 8), "pointer", 0);
        args.forEach(([type, value], index) => {
            const at = BigInt((index + 1) * 8);
            hook.write(values + at, type === "bool" ? "bool" : "i32", value);
            hook.write(params + at, "pointer", values + at);
            hook.write(names + at, "pointer", strings[index + 1]);
            hook.call(qt.metaType, "pointer", types + at, META_TYPES[type]);
        });
        const invoked = hook.call(qt.invokeNamed, "bool", object, strings[0], QUEUED, count, params, names, types);
        [table, ...strings].forEach((address) => hook.free(address));
        if (!invoked) throw new Error(`PCSX2's EmuThread has no ${name}`);
    };

    let emuThread = 0n;
    const started = hook.intercept(qt.start, ["pointer", "i32"], "void", ([thread]) => {
        if (!emuThread && className(thread) === "EmuThread") emuThread = thread;
        return hook.next;
    });

    const apply = ({ action, paused }: { action: string, paused?: boolean }) => {
        if (!emuThread) throw new Error("PCSX2's EmuThread has not started");
        const slot = /^(save|load)_state_(\d+)$/.exec(action);
        if (slot?.[1] === "save") invoke(emuThread, "saveStateToSlot", ["int", Number(slot[2])]);
        else if (slot) invoke(emuThread, "loadStateFromSlot", ["int", Number(slot[2])], ["bool", false]);
        else if (action === "pause") invoke(emuThread, "setVMPaused", ["bool", paused !== false]);
        else return UNHANDLED;
        hook.log(`ran ${action}${action === "pause" ? ` paused=${paused !== false}` : ""}`);
        return HANDLED;
    };

    channel.handle((request) => {
        try {
            return apply(JSON.parse(String.fromCharCode(...request)));
        } catch (error) {
            hook.log(`leaving the action to its hotkey: ${error}`);
            return UNHANDLED;
        }
    });
    hook.log(`serving PCSX2 actions: ${started}`);
}
