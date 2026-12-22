/**
 * A hook script that routes the Qt dialogs an emulator opens to the Polymer theme, so message
 * boxes and text prompts never block a hidden emulator window. List `qtDialogs` in an emulator
 * plugin's `hooks.scripts`.
 *
 * @module
 */

/** A native argument or return type. */
export type NativeType = "void" | "bool" | "i32" | "u32" | "pointer";

/** A dialog shown by the theme. */
export type PromptRequest = {
    kind: "keyboard" | "message",
    title: string,
    text: string,
    initialText?: string,
    maxLength?: number | null,
    error: string | null,
    buttons: { label: string, role: string | null }[],
};

/** The theme's answer to a prompt. */
export type PromptReply = { button: number | null, text?: string | null };

/** The part of the `polymer:hook` API this script uses. */
export type QtDialogsHook = {
    module(name?: string): bigint,
    symbol(module: bigint, name: string): bigint,
    read(address: bigint, type: "pointer"): bigint,
    readUtf8(address: bigint, length?: number): string,
    readUtf16(address: bigint, length?: number): string,
    alloc(size: number): bigint,
    free(address: bigint): void,
    utf16(text: string): bigint,
    call(address: bigint, returns: "void", ...args: (number | bigint | boolean)[]): undefined,
    call(address: bigint, returns: "bool", ...args: (number | bigint | boolean)[]): boolean,
    call(address: bigint, returns: "i32" | "u32", ...args: (number | bigint | boolean)[]): number,
    call(address: bigint, returns: "pointer", ...args: (number | bigint | boolean)[]): bigint,
    callStruct(address: bigint, result: bigint, ...args: (number | bigint | boolean)[]): void,
    atomicAdd(address: bigint, delta: number): number,
    intercept(
        address: bigint,
        params: NativeType[],
        returns: NativeType,
        callback: (args: any[], original: (...args: (number | bigint | boolean)[]) => unknown) => unknown,
        options?: { pump?: bigint },
    ): boolean,
    prompt(request: PromptRequest): Promise<PromptReply>,
    log(message: string): void,
    readonly next: symbol,
    readonly platform: { os: "windows" | "macos" | "linux", arch: "x86_64" | "aarch64" },
};

/** Installs the dialog hooks in the emulator process. */
export function qtDialogs(hook: QtDialogsHook): void {
    const { os } = hook.platform;
    const itanium = os !== "windows";
    const widgets = hook.module({ windows: "Qt6Widgets.dll", macos: "QtWidgets", linux: "libQt6Widgets.so.6" }[os]);
    const core = hook.module({ windows: "Qt6Core.dll", macos: "QtCore", linux: "libQt6Core.so.6" }[os]);
    if (!widgets || !core) {
        return hook.log("Qt widgets are not loaded; dialog hooks are disabled");
    }
    const symbols: Record<string, readonly [bigint, string]> = itanium ? {
        exec: [widgets, "_ZN7QDialog4execEv"],
        setVisible: [widgets, "_ZN7QDialog10setVisibleEb"],
        reject: [widgets, "_ZN7QDialog6rejectEv"],
        result: [widgets, "_ZNK7QDialog6resultEv"],
        setResult: [widgets, "_ZN7QDialog9setResultEi"],
        windowTitle: [widgets, "_ZNK7QWidget11windowTitleEv"],
        labelText: [widgets, "_ZNK6QLabel4textEv"],
        lineEditText: [widgets, "_ZNK9QLineEdit4textEv"],
        lineEditSetText: [widgets, "_ZN9QLineEdit7setTextERK7QString"],
        lineEditAcceptable: [widgets, "_ZNK9QLineEdit18hasAcceptableInputEv"],
        lineEditMaxLength: [widgets, "_ZNK9QLineEdit9maxLengthEv"],
        textEditText: [widgets, "_ZNK9QTextEdit11toPlainTextEv"],
        textEditSetText: [widgets, "_ZN9QTextEdit12setPlainTextERK7QString"],
        buttonText: [widgets, "_ZNK15QAbstractButton4textEv"],
        click: [widgets, "_ZN15QAbstractButton5clickEv"],
        boxButtons: [widgets, "_ZNK16QDialogButtonBox7buttonsEv"],
        boxRole: [widgets, "_ZNK16QDialogButtonBox10buttonRoleEP15QAbstractButton"],
        messageText: [widgets, "_ZNK11QMessageBox4textEv"],
        messageDetail: [widgets, "_ZNK11QMessageBox15informativeTextEv"],
        messageButtons: [widgets, "_ZNK11QMessageBox7buttonsEv"],
        messageRole: [widgets, "_ZNK11QMessageBox10buttonRoleEP15QAbstractButton"],
        className: [core, "_ZNK11QMetaObject9classNameEv"],
        inherits: [core, "_ZNK11QMetaObject8inheritsEPKS_"],
        string: [core, "_ZN7QStringC1EPK5QCharx"],
        deallocate: [core, "_ZN10QArrayData10deallocateEPS_xx"],
        processEvents: [core, "_ZN16QCoreApplication13processEventsE6QFlagsIN10QEventLoop17ProcessEventsFlagEEi"],
        label: [widgets, "_ZN6QLabel16staticMetaObjectE"],
        lineEdit: [widgets, "_ZN9QLineEdit16staticMetaObjectE"],
        textEdit: [widgets, "_ZN9QTextEdit16staticMetaObjectE"],
        button: [widgets, "_ZN15QAbstractButton16staticMetaObjectE"],
        buttonBox: [widgets, "_ZN16QDialogButtonBox16staticMetaObjectE"],
        messageBox: [widgets, "_ZN11QMessageBox16staticMetaObjectE"],
    } : {
        exec: [widgets, "?exec@QDialog@@UEAAHXZ"],
        setVisible: [widgets, "?setVisible@QDialog@@UEAAX_N@Z"],
        reject: [widgets, "?reject@QDialog@@UEAAXXZ"],
        result: [widgets, "?result@QDialog@@QEBAHXZ"],
        setResult: [widgets, "?setResult@QDialog@@QEAAXH@Z"],
        windowTitle: [widgets, "?windowTitle@QWidget@@QEBA?AVQString@@XZ"],
        labelText: [widgets, "?text@QLabel@@QEBA?AVQString@@XZ"],
        lineEditText: [widgets, "?text@QLineEdit@@QEBA?AVQString@@XZ"],
        lineEditSetText: [widgets, "?setText@QLineEdit@@QEAAXAEBVQString@@@Z"],
        lineEditAcceptable: [widgets, "?hasAcceptableInput@QLineEdit@@QEBA_NXZ"],
        lineEditMaxLength: [widgets, "?maxLength@QLineEdit@@QEBAHXZ"],
        textEditText: [widgets, "?toPlainText@QTextEdit@@QEBA?AVQString@@XZ"],
        textEditSetText: [widgets, "?setPlainText@QTextEdit@@QEAAXAEBVQString@@@Z"],
        buttonText: [widgets, "?text@QAbstractButton@@QEBA?AVQString@@XZ"],
        click: [widgets, "?click@QAbstractButton@@QEAAXXZ"],
        boxButtons: [widgets, "?buttons@QDialogButtonBox@@QEBA?AV?$QList@PEAVQAbstractButton@@@@XZ"],
        boxRole: [widgets, "?buttonRole@QDialogButtonBox@@QEBA?AW4ButtonRole@1@PEAVQAbstractButton@@@Z"],
        messageText: [widgets, "?text@QMessageBox@@QEBA?AVQString@@XZ"],
        messageDetail: [widgets, "?informativeText@QMessageBox@@QEBA?AVQString@@XZ"],
        messageButtons: [widgets, "?buttons@QMessageBox@@QEBA?AV?$QList@PEAVQAbstractButton@@@@XZ"],
        messageRole: [widgets, "?buttonRole@QMessageBox@@QEBA?AW4ButtonRole@1@PEAVQAbstractButton@@@Z"],
        className: [core, "?className@QMetaObject@@QEBAPEBDXZ"],
        inherits: [core, "?inherits@QMetaObject@@QEBA_NPEBU1@@Z"],
        string: [core, "??0QString@@QEAA@PEBVQChar@@_J@Z"],
        deallocate: [core, "?deallocate@QArrayData@@SAXPEAU1@_J1@Z"],
        processEvents: [core, "?processEvents@QCoreApplication@@SAXV?$QFlags@W4ProcessEventsFlag@QEventLoop@@@@H@Z"],
        label: [widgets, "?staticMetaObject@QLabel@@2UQMetaObject@@B"],
        lineEdit: [widgets, "?staticMetaObject@QLineEdit@@2UQMetaObject@@B"],
        textEdit: [widgets, "?staticMetaObject@QTextEdit@@2UQMetaObject@@B"],
        button: [widgets, "?staticMetaObject@QAbstractButton@@2UQMetaObject@@B"],
        buttonBox: [widgets, "?staticMetaObject@QDialogButtonBox@@2UQMetaObject@@B"],
        messageBox: [widgets, "?staticMetaObject@QMessageBox@@2UQMetaObject@@B"],
    };
    const qt: Record<string, bigint> = {};
    for (const [name, [module, symbol]] of Object.entries(symbols)) {
        qt[name] = hook.symbol(module, symbol);
        if (!qt[name]) return hook.log(`Qt is missing ${symbol}`);
    }

    type Button = { button: bigint, label: string, role: number };
    type Edit = { object: bigint, line: boolean };
    type Prompt = { dialog: bigint, request: PromptRequest, edit?: Edit, buttons: Button[], messageBox: boolean };
    type Found = { labels: string[], edit?: Edit, buttons: Button[] };

    const ROLES = ["accept", "reject", "destructive", "action", "help", "yes", "no", "reset", "apply"];
    const DIALOGS = ["QtKeyboardDialog", "custom_dialog"];
    const PENDING = -2147483648;
    let applying = false;
    let rejection: string | null = null;

    const release = (array: bigint, unit: number) => {
        const header = hook.read(array, "pointer");
        if (header && hook.atomicAdd(header, -1) === 1) hook.call(qt.deallocate, "void", header, unit, 8);
    };
    const list = (array: bigint) => {
        const data = hook.read(array + 8n, "pointer");
        return Array.from({ length: Number(hook.read(array + 16n, "pointer")) }, (_, index) => hook.read(data + BigInt(index * 8), "pointer"));
    };
    const getValue = (getter: bigint, object: bigint, value: bigint) => {
        if (itanium) hook.callStruct(getter, value, object);
        else hook.call(getter, "pointer", object, value);
    };
    const string = (getter: bigint, object: bigint) => {
        const value = hook.alloc(24);
        getValue(getter, object, value);
        const text = hook.readUtf16(hook.read(value + 8n, "pointer"), Number(hook.read(value + 16n, "pointer")));
        release(value, 2);
        hook.free(value);
        return text;
    };
    const meta = (object: bigint) => hook.call(hook.read(hook.read(object, "pointer"), "pointer"), "pointer", object);
    const inherits = (object: bigint, type: bigint) => hook.call(qt.inherits, "bool", meta(object), type);
    const className = (object: bigint) => hook.readUtf8(hook.call(qt.className, "pointer", meta(object)));
    const children = (object: bigint) => list(hook.read(object + 8n, "pointer") + 24n);
    const messageText = (box: bigint) => {
        const text = string(qt.messageText, box);
        const detail = string(qt.messageDetail, box);
        return detail ? `${text}\n\n${detail}` : text;
    };
    const buttons = (owner: bigint, getter: bigint, role: bigint): Button[] => {
        const value = hook.alloc(24);
        getValue(getter, owner, value);
        const found = list(value).map((button) => ({
            button,
            label: string(qt.buttonText, button),
            role: hook.call(role, "i32", owner, button),
        }));
        release(value, 8);
        hook.free(value);
        return found;
    };
    const editText = (edit: Edit) => string(edit.line ? qt.lineEditText : qt.textEditText, edit.object);
    const setEditText = (edit: Edit, text: string) => {
        const units = hook.utf16(text);
        const value = hook.alloc(24);
        hook.call(qt.string, "pointer", value, units, text.length);
        hook.call(edit.line ? qt.lineEditSetText : qt.textEditSetText, "void", edit.object, value);
        release(value, 2);
        hook.free(value);
        hook.free(units);
    };

    const collect = (parent: bigint, found: Found): Found => {
        for (const child of children(parent)) {
            if (inherits(child, qt.label)) found.labels.push(string(qt.labelText, child));
            else if (inherits(child, qt.lineEdit)) found.edit ??= { object: child, line: true };
            else if (inherits(child, qt.textEdit)) found.edit ??= { object: child, line: false };
            else if (inherits(child, qt.buttonBox)) found.buttons.push(...buttons(child, qt.boxButtons, qt.boxRole));
            else if (inherits(child, qt.button)) found.buttons.push({ button: child, label: string(qt.buttonText, child), role: -1 });
            else collect(child, found);
        }
        return found;
    };

    const describe = (dialog: bigint, request: Pick<PromptRequest, "kind" | "text" | "initialText" | "maxLength">, found: Found, messageBox: boolean): Prompt => ({
        dialog,
        request: {
            ...request,
            title: string(qt.windowTitle, dialog),
            error: null,
            buttons: found.buttons.map(({ label, role }) => ({ label: label.replaceAll("&", ""), role: ROLES[role] ?? null })),
        },
        edit: found.edit,
        buttons: found.buttons,
        messageBox,
    });

    const capture = (dialog: bigint): Prompt | undefined => {
        if (inherits(dialog, qt.messageBox)) {
            const found = { labels: [], buttons: buttons(dialog, qt.messageButtons, qt.messageRole) };
            return describe(dialog, { kind: "message", text: messageText(dialog) }, found, true);
        }
        if (!DIALOGS.includes(className(dialog))) return undefined;
        const found = collect(dialog, { labels: [], buttons: [] });
        if (found.edit) {
            const initialText = editText(found.edit);
            const maxLength = found.edit.line ? hook.call(qt.lineEditMaxLength, "i32", found.edit.object) : null;
            const counter = maxLength === null ? null : `${initialText.length}/${maxLength}`;
            const text = found.labels.filter((label) => label !== counter).join("\n");
            return describe(dialog, { kind: "keyboard", text, initialText, maxLength }, found, false);
        }
        if (!found.buttons.length) return undefined;
        return describe(dialog, { kind: "message", text: found.labels.join("\n") }, found, false);
    };

    const cancel = ({ buttons, messageBox }: Prompt) =>
        buttons.find(({ role }) => role === 1 || role === 6) ?? (messageBox ? buttons.at(-1) : undefined);

    const apply = (prompt: Prompt, reply: PromptReply) => {
        if (prompt.edit && typeof reply.text === "string") setEditText(prompt.edit, reply.text);
        const chosen = typeof reply.button === "number" ? prompt.buttons[reply.button] : cancel(prompt);
        const accepting = chosen !== undefined && [0, 5, -1].includes(chosen.role);
        if (accepting && prompt.edit?.line && !hook.call(qt.lineEditAcceptable, "bool", prompt.edit.object)) {
            rejection = "The game does not accept this text.";
            return;
        }
        if (chosen) hook.call(qt.click, "void", chosen.button);
        else hook.call(qt.reject, "void", prompt.dialog);
    };

    const resolve = async (prompt: Prompt) => {
        let error: string | null = null;
        for (;;) {
            const reply = await hook.prompt({ ...prompt.request, error });
            hook.call(qt.setResult, "void", prompt.dialog, PENDING);
            applying = true;
            try {
                apply(prompt, reply);
            } finally {
                applying = false;
            }
            const result = hook.call(qt.result, "i32", prompt.dialog);
            if (result !== PENDING) return result;
            error = rejection ?? "The emulator did not accept this answer.";
            rejection = null;
        }
    };

    const captureError = (dialog: bigint) => {
        if (!applying || !inherits(dialog, qt.messageBox)) return false;
        rejection = messageText(dialog);
        return true;
    };

    const options = { pump: qt.processEvents };
    const exec = hook.intercept(qt.exec, ["pointer"], "i32", ([dialog]) => {
        if (captureError(dialog)) return 0;
        const found = capture(dialog);
        return found ? resolve(found) : hook.next;
    }, options);
    const setVisible = hook.intercept(qt.setVisible, ["pointer", "bool"], "void", ([dialog, visible]) => {
        if (!visible) return hook.next;
        if (captureError(dialog)) return undefined;
        const found = capture(dialog);
        return found ? resolve(found) : hook.next;
    }, options);
    hook.log(`installed Qt dialog hooks: ${exec && setVisible}`);
}
