import type { HookApi, HookChannel } from "polymer:hook";

/**
 * Applies Wii Remote sources inside Dolphin. A request is `[source × 4, reload port or 255, relative input]`; the
 * reply is the four sources Dolphin shows afterwards, or an empty array when its settings are missing.
 */
export function controllers(hook: HookApi, channel?: HookChannel) {
    const macos = hook.platform.os === "macos";
    const [widgets, gui, core] = (macos ? ["QtWidgets", "QtGui", "QtCore"] : ["Qt6Widgets.dll", "Qt6Gui.dll", "Qt6Core.dll"])
        .map((name) => hook.module(name));
    if (!channel || !widgets || !gui || !core) {
        return hook.log("Qt or the plugin channel is missing; controller hooks are disabled");
    }
    const symbols: Record<string, readonly [bigint, string]> = macos ? {
        topLevelWidgets: [widgets, "_ZN12QApplication15topLevelWidgetsEv"],
        setCurrentIndex: [widgets, "_ZN9QComboBox15setCurrentIndexEi"],
        currentIndex: [widgets, "_ZNK9QComboBox12currentIndexEv"],
        comboCount: [widgets, "_ZNK9QComboBox5countEv"],
        itemText: [widgets, "_ZNK9QComboBox8itemTextEi"],
        buttonText: [widgets, "_ZNK15QAbstractButton4textEv"],
        isChecked: [widgets, "_ZNK15QAbstractButton9isCheckedEv"],
        groupTitle: [widgets, "_ZNK9QGroupBox5titleEv"],
        click: [widgets, "_ZN15QAbstractButton5clickEv"],
        close: [widgets, "_ZN7QWidget5closeEv"],
        window: [widgets, "_ZNK7QWidget6windowEv"],
        actionText: [gui, "_ZNK7QAction4textEv"],
        activate: [gui, "_ZN7QAction8activateENS_11ActionEventE"],
        className: [core, "_ZNK11QMetaObject9classNameEv"],
        inherits: [core, "_ZNK11QMetaObject8inheritsEPKS_"],
        deallocate: [core, "_ZN10QArrayData10deallocateEPS_xx"],
        combo: [widgets, "_ZN9QComboBox16staticMetaObjectE"],
        button: [widgets, "_ZN15QAbstractButton16staticMetaObjectE"],
        checkBox: [widgets, "_ZN9QCheckBox16staticMetaObjectE"],
        groupBox: [widgets, "_ZN9QGroupBox16staticMetaObjectE"],
        action: [gui, "_ZN7QAction16staticMetaObjectE"],
    } : {
        exec: [widgets, "?exec@QApplication@@SAHXZ"],
        topLevelWidgets: [widgets, "?topLevelWidgets@QApplication@@SA?AV?$QList@PEAVQWidget@@@@XZ"],
        setCurrentIndex: [widgets, "?setCurrentIndex@QComboBox@@QEAAXH@Z"],
        currentIndex: [widgets, "?currentIndex@QComboBox@@QEBAHXZ"],
        comboCount: [widgets, "?count@QComboBox@@QEBAHXZ"],
        itemText: [widgets, "?itemText@QComboBox@@QEBA?AVQString@@H@Z"],
        buttonText: [widgets, "?text@QAbstractButton@@QEBA?AVQString@@XZ"],
        isChecked: [widgets, "?isChecked@QAbstractButton@@QEBA_NXZ"],
        groupTitle: [widgets, "?title@QGroupBox@@QEBA?AVQString@@XZ"],
        click: [widgets, "?click@QAbstractButton@@QEAAXXZ"],
        close: [widgets, "?close@QWidget@@QEAA_NXZ"],
        window: [widgets, "?window@QWidget@@QEBAPEAV1@XZ"],
        actionText: [gui, "?text@QAction@@QEBA?AVQString@@XZ"],
        activate: [gui, "?activate@QAction@@QEAAXW4ActionEvent@1@@Z"],
        className: [core, "?className@QMetaObject@@QEBAPEBDXZ"],
        inherits: [core, "?inherits@QMetaObject@@QEBA_NPEBU1@@Z"],
        deallocate: [core, "?deallocate@QArrayData@@SAXPEAU1@_J1@Z"],
        combo: [widgets, "?staticMetaObject@QComboBox@@2UQMetaObject@@B"],
        button: [widgets, "?staticMetaObject@QAbstractButton@@2UQMetaObject@@B"],
        checkBox: [widgets, "?staticMetaObject@QCheckBox@@2UQMetaObject@@B"],
        groupBox: [widgets, "?staticMetaObject@QGroupBox@@2UQMetaObject@@B"],
        action: [gui, "?staticMetaObject@QAction@@2UQMetaObject@@B"],
        setTimer: [hook.module("user32.dll"), "SetTimer"],
    };
    const qt: Record<string, bigint> = {};
    for (const [name, [module, symbol]] of Object.entries(symbols)) {
        qt[name] = hook.symbol(module, symbol);
        if (!qt[name]) return hook.log(`missing ${symbol}`);
    }

    const PORTS = [0, 1, 2, 3];
    const REAL = 2;
    const NO_RELOAD = 255;

    const release = (array: bigint, unit: number) => {
        const header = hook.read(array, "pointer");
        if (header && hook.atomicAdd(header, -1) === 1) hook.call(qt.deallocate, "void", header, unit, 8);
    };
    const list = (array: bigint) => {
        const data = hook.read(array + 8n, "pointer");
        return Array.from({ length: Number(hook.read(array + 16n, "pointer")) }, (_, index) => hook.read(data + BigInt(index * 8), "pointer"));
    };
    const string = (getter: bigint, object: bigint, ...args: number[]) => {
        const value = hook.alloc(24);
        if (macos) hook.callStruct(getter, value, object, ...args);
        else hook.call(getter, "pointer", object, value, ...args);
        const text = hook.readUtf16(hook.read(value + 8n, "pointer"), Number(hook.read(value + 16n, "pointer")));
        release(value, 2);
        hook.free(value);
        return text;
    };
    const meta = (object: bigint) => hook.call(hook.read(hook.read(object, "pointer"), "pointer"), "pointer", object);
    const inherits = (object: bigint, type: bigint) => hook.call(qt.inherits, "bool", meta(object), type);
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
    const topLevel = () => {
        const value = hook.alloc(24);
        hook.callStruct(qt.topLevelWidgets, value);
        const found = list(value);
        release(value, 8);
        hook.free(value);
        return found;
    };
    const find = (name: string) => topLevel().flatMap((window) => [window, ...descendants(window)])
        .find((object) => className(object) === name);

    const controllersWidget = () => {
        const existing = find("WiimoteControllersWidget");
        if (existing) return { widget: existing, opened: false };
        const action = topLevel().flatMap(descendants)
            .find((object) => inherits(object, qt.action) && string(qt.actionText, object) === "Controllers");
        if (!action) return undefined;
        hook.call(qt.activate, "void", action, 0);
        const widget = find("WiimoteControllersWidget");
        return widget ? { widget, opened: true } : undefined;
    };

    const apply = (request: Uint8Array) => {
        const started = Date.now();
        const wanted = PORTS.map((port) => request[port]);
        const found = controllersWidget();
        if (!found) {
            hook.log("Dolphin's Wii Remote settings were not found");
            return new Uint8Array();
        }
        const inside = descendants(found.widget);
        const sources = inside.filter((object) => inherits(object, qt.combo)
            && hook.call(qt.comboCount, "i32", object) === 3 && string(qt.itemText, object, 0) === "None");
        const configure = inside.filter((object) => inherits(object, qt.button) && string(qt.buttonText, object) === "Configure");
        if (sources.length !== PORTS.length || configure.length !== PORTS.length) {
            hook.log(`expected 4 Wii Remote sources, found ${sources.length} sources and ${configure.length} buttons`);
            return new Uint8Array();
        }
        const order = [...PORTS.filter((port) => wanted[port] === REAL), ...PORTS.filter((port) => wanted[port] !== REAL)];
        for (const port of order) {
            if (hook.call(qt.currentIndex, "i32", sources[port]) !== wanted[port]) {
                hook.call(qt.setCurrentIndex, "void", sources[port], wanted[port]);
            }
        }
        const sourcesAt = Date.now();
        const reload = request[PORTS.length];
        if (reload !== NO_RELOAD) {
            hook.call(qt.click, "void", configure[reload]);
            const mapping = children(found.widget).find((object) => className(object) === "MappingWindow");
            const point = mapping && descendants(mapping)
                .find((object) => inherits(object, qt.groupBox) && string(qt.groupTitle, object) === "Point");
            const relative = point && descendants(point).find((object) => inherits(object, qt.checkBox));
            if (relative) {
                const before = hook.call(qt.isChecked, "bool", relative);
                if (before !== !!request[PORTS.length + 1]) hook.call(qt.click, "void", relative);
                hook.log(`Wii Remote ${reload + 1} Relative Input ${before} -> ${hook.call(qt.isChecked, "bool", relative)}`);
            } else {
                hook.log(`Wii Remote ${reload + 1} Relative Input was not found`);
            }
            if (mapping) hook.call(qt.close, "bool", mapping);
        }
        const after = sources.map((combo) => hook.call(qt.currentIndex, "i32", combo));
        if (found.opened) hook.call(qt.close, "bool", hook.call(qt.window, "pointer", found.widget));
        hook.log(`applied Wii Remote sources ${JSON.stringify(after)} reload=${reload} opened=${found.opened} sourcesMs=${sourcesAt - started} totalMs=${Date.now() - started}`);
        return new Uint8Array(after);
    };

    if (macos) {
        channel.handle((request) => new Promise((resolve) => hook.main!(() => resolve(apply(request)))));
        return hook.log("serving Wii Remote sources on the main queue");
    }
    const queue: { request: Uint8Array, resolve: (reply: Uint8Array) => void }[] = [];
    channel.handle((request) => new Promise((resolve) => queue.push({ request, resolve })));
    const timer = hook.callback(["pointer", "u32", "pointer", "u32"], "void", () => {
        const next = queue.shift();
        if (next) next.resolve(apply(next.request));
    });
    const exec = hook.intercept(qt.exec, [], "i32", () => {
        hook.call(qt.setTimer, "pointer", 0, 0, 50, timer);
        return hook.next;
    });
    hook.log(`serving Wii Remote sources: ${exec && timer !== 0n}`);
}
