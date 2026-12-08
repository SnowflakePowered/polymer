/**
 * A hook script that routes the Qt dialogs an emulator opens to the Polymer theme, so message
 * boxes and text prompts never block a hidden emulator window. List `qtDialogs` in an emulator
 * plugin's `hooks.scripts`.
 *
 * @module
 */
import type { HookApi, PromptReply, PromptRequest } from "polymer:hook";

export function qtDialogs(hook: HookApi) {
    const widgets = hook.module("Qt6Widgets.dll");
    const core = hook.module("Qt6Core.dll");
    if (!widgets || !core) {
        return hook.log("Qt widgets are not loaded; dialog hooks are disabled");
    }
    const symbols = {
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
    } as const;
    const qt = {} as Record<keyof typeof symbols, number>;
    for (const [name, [module, symbol]] of Object.entries(symbols)) {
        qt[name as keyof typeof symbols] = hook.symbol(module, symbol);
        if (!qt[name as keyof typeof symbols]) return hook.log(`Qt is missing ${symbol}`);
    }

    type Button = { button: number, label: string, role: number };
    type Edit = { object: number, line: boolean };
    type Prompt = { dialog: number, request: PromptRequest, edit?: Edit, buttons: Button[], messageBox: boolean };
    type Found = { labels: string[], edit?: Edit, buttons: Button[] };

    const ROLES = ["accept", "reject", "destructive", "action", "help", "yes", "no", "reset", "apply"];
    const DIALOGS = ["QtKeyboardDialog", "custom_dialog"];
    const PENDING = -2147483648;
    let applying = false;
    let rejection: string | null = null;

    const release = (array: number, unit: number) => {
        const header = hook.read(array, "pointer");
        if (header && hook.atomicAdd(header, -1) === 1) hook.call(qt.deallocate, "void", header, unit, 8);
    };
    const list = (array: number) => {
        const data = hook.read(array + 8, "pointer");
        return Array.from({ length: hook.read(array + 16, "pointer") }, (_, index) => hook.read(data + index * 8, "pointer"));
    };
    const string = (getter: number, object: number) => {
        const value = hook.alloc(24);
        hook.call(getter, "pointer", object, value);
        const text = hook.readUtf16(hook.read(value + 8, "pointer"), hook.read(value + 16, "pointer"));
        release(value, 2);
        hook.free(value);
        return text;
    };
    const meta = (object: number) => hook.call(hook.read(hook.read(object, "pointer"), "pointer"), "pointer", object);
    const inherits = (object: number, type: number) => hook.call(qt.inherits, "bool", meta(object), type);
    const className = (object: number) => hook.readUtf8(hook.call(qt.className, "pointer", meta(object)));
    const children = (object: number) => list(hook.read(object + 8, "pointer") + 24);
    const messageText = (box: number) => {
        const text = string(qt.messageText, box);
        const detail = string(qt.messageDetail, box);
        return detail ? `${text}\n\n${detail}` : text;
    };
    const buttons = (owner: number, getter: number, role: number): Button[] => {
        const value = hook.alloc(24);
        hook.call(getter, "pointer", owner, value);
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

    const collect = (parent: number, found: Found): Found => {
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

    const describe = (dialog: number, request: Pick<PromptRequest, "kind" | "text" | "initialText" | "maxLength">, found: Found, messageBox: boolean): Prompt => ({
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

    const capture = (dialog: number): Prompt | undefined => {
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

    const captureError = (dialog: number) => {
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
