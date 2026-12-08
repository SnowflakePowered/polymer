import type { HookApi, PromptRequest } from "polymer:hook";

export function osk(hook: HookApi) {
    const CREATE = 0;
    const SET_TEXT = 3;
    const CLOSE = 4;
    const OWN_CLOSE = 12;
    const CONFIRM = 0;
    const CANCEL = 1;
    const macos = hook.platform.os === "macos";
    const vtables = hook.vtables(hook.module(), macos ? "N3rsx8overlays10osk_dialogE" : ".?AUosk_dialog@overlays@rsx@@");
    const base = vtables.find((entry) => entry.offset !== 0);
    const own = vtables.find((entry) => entry.offset === 0);
    if (base === undefined || (macos && own === undefined)) {
        return hook.log("RPCS3's native on-screen keyboard was not found");
    }
    const slot = (index: number) => base.address + index * 8;
    const setText = hook.read(slot(SET_TEXT), "pointer");
    const close = hook.read(slot(CLOSE), "pointer");
    const open = new Map<number, number>();
    let generation = 0;

    const STRING = macos ? 24 : 32;
    const string = (address: number, unit: 1 | 2) => {
        const tag = hook.read(address + 20, "u32");
        const long = macos ? tag >= 0x80000000 : hook.read(address + 24, "pointer") >= 16 / unit;
        const size = macos && !long ? tag >>> 24 : hook.read(address + (macos ? 8 : 16), "pointer");
        const data = long ? hook.read(address, "pointer") : address;
        return unit === 1 ? hook.readUtf8(data, size) : hook.readUtf16(data, size);
    };

    const answer = async (dialog: number, id: number, request: PromptRequest) => {
        const reply = await hook.prompt(request);
        if (open.get(dialog) !== id) return;
        open.delete(dialog);
        if (reply.button !== 0) return hook.call(close, "void", dialog, CANCEL);
        const text = reply.text ?? "";
        const units = hook.utf16(text);
        const value = hook.alloc(STRING);
        hook.write(value, "pointer", units);
        if (macos) {
            hook.write(value + 8, "pointer", text.length);
            hook.write(value + 16, "u32", text.length + 1);
            hook.write(value + 20, "u32", 0x80000000);
        } else {
            hook.write(value + 16, "pointer", text.length);
            hook.write(value + 24, "pointer", Math.max(text.length, 8));
        }
        hook.call(setText, "void", dialog, value);
        hook.call(close, "void", dialog, CONFIRM);
        hook.free(value);
        hook.free(units);
    };

    const created = hook.patch(slot(CREATE), ["pointer", "pointer"], "void", ([dialog, params], create) => {
        create(dialog, params);
        const id = ++generation;
        open.set(dialog, id);
        const initial = hook.read(params + STRING * 2, "pointer");
        const request: PromptRequest = {
            kind: "keyboard",
            title: string(params, 1),
            text: string(params + STRING, 2),
            initialText: initial ? hook.readUtf16(initial) : "",
            maxLength: hook.read(params + STRING * 2 + 8, "u32"),
            error: null,
            buttons: [{ label: "OK", role: "accept" }, { label: "Cancel", role: "reject" }],
        };
        hook.thread(() => answer(dialog, id, request));
    });
    const closed = hook.patch(slot(CLOSE), ["pointer", "i32"], "void", ([dialog]) => {
        open.delete(dialog);
        return hook.next;
    });
    const ownClosed = !macos || hook.patch(own!.address + OWN_CLOSE * 8, ["pointer", "i32"], "void", ([dialog]) => {
        open.delete(dialog + base.offset);
        return hook.next;
    });
    hook.log(`patched RPCS3's on-screen keyboard: ${created && closed && ownClosed}`);
}
