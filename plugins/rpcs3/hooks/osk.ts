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
    const slot = (index: number) => base.address + BigInt(index * 8);
    const setText = hook.read(slot(SET_TEXT), "pointer");
    const close = hook.read(slot(CLOSE), "pointer");
    const open = new Map<bigint, number>();
    let generation = 0;

    const STRING = macos ? 24n : 32n;
    const string = (address: bigint, unit: 1 | 2) => {
        const tag = hook.read(address + 20n, "u32");
        const long = macos ? tag >= 0x80000000 : hook.read(address + 24n, "pointer") >= BigInt(16 / unit);
        const size = macos && !long ? tag >>> 24 : Number(hook.read(address + (macos ? 8n : 16n), "pointer"));
        const data = long ? hook.read(address, "pointer") : address;
        return unit === 1 ? hook.readUtf8(data, size) : hook.readUtf16(data, size);
    };

    const answer = async (dialog: bigint, id: number, request: PromptRequest) => {
        const reply = await hook.prompt(request);
        if (open.get(dialog) !== id) return;
        open.delete(dialog);
        if (reply.button !== 0) return hook.call(close, "void", dialog, CANCEL);
        const text = reply.text ?? "";
        const units = hook.utf16(text);
        const value = hook.alloc(Number(STRING));
        hook.write(value, "pointer", units);
        if (macos) {
            hook.write(value + 8n, "pointer", text.length);
            hook.write(value + 16n, "u32", text.length + 1);
            hook.write(value + 20n, "u32", 0x80000000);
        } else {
            hook.write(value + 16n, "pointer", text.length);
            hook.write(value + 24n, "pointer", Math.max(text.length, 8));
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
        const initial = hook.read(params + STRING * 2n, "pointer");
        const request: PromptRequest = {
            kind: "keyboard",
            title: string(params, 1),
            text: string(params + STRING, 2),
            initialText: initial ? hook.readUtf16(initial) : "",
            maxLength: hook.read(params + STRING * 2n + 8n, "u32"),
            error: null,
            buttons: [{ label: "OK", role: "accept" }, { label: "Cancel", role: "reject" }],
        };
        hook.thread(() => answer(dialog, id, request));
    });
    const closed = hook.patch(slot(CLOSE), ["pointer", "i32"], "void", ([dialog]) => {
        open.delete(dialog);
        return hook.next;
    });
    const ownClosed = !macos || hook.patch(own!.address + BigInt(OWN_CLOSE * 8), ["pointer", "i32"], "void", ([dialog]) => {
        open.delete(dialog + BigInt(base.offset));
        return hook.next;
    });
    hook.log(`patched RPCS3's on-screen keyboard: ${created && closed && ownClosed}`);
}
