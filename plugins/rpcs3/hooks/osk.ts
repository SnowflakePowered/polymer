import type { HookApi, PromptRequest } from "polymer:hook";

export function osk(hook: HookApi) {
    const CREATE = 0;
    const SET_TEXT = 3;
    const CLOSE = 4;
    const CONFIRM = 0;
    const CANCEL = 1;
    const vtable = hook.vtables(hook.module(), ".?AUosk_dialog@overlays@rsx@@")
        .find((entry) => entry.offset !== 0)?.address;
    if (vtable === undefined) {
        return hook.log("RPCS3's native on-screen keyboard was not found");
    }
    const slot = (index: number) => vtable + index * 8;
    const setText = hook.read(slot(SET_TEXT), "pointer");
    const close = hook.read(slot(CLOSE), "pointer");
    const open = new Map<number, number>();
    let generation = 0;

    const string = (address: number, unit: 1 | 2) => {
        const size = hook.read(address + 16, "pointer");
        const data = hook.read(address + 24, "pointer") >= 16 / unit ? hook.read(address, "pointer") : address;
        return unit === 1 ? hook.readUtf8(data, size) : hook.readUtf16(data, size);
    };

    const answer = async (dialog: number, id: number, request: PromptRequest) => {
        const reply = await hook.prompt(request);
        if (open.get(dialog) !== id) return;
        open.delete(dialog);
        if (reply.button !== 0) return hook.call(close, "void", dialog, CANCEL);
        const text = reply.text ?? "";
        const units = hook.utf16(text);
        const value = hook.alloc(32);
        hook.write(value, "pointer", units);
        hook.write(value + 16, "pointer", text.length);
        hook.write(value + 24, "pointer", Math.max(text.length, 8));
        hook.call(setText, "void", dialog, value);
        hook.call(close, "void", dialog, CONFIRM);
        hook.free(value);
        hook.free(units);
    };

    const created = hook.patch(slot(CREATE), ["pointer", "pointer"], "void", ([dialog, params], create) => {
        create(dialog, params);
        const id = ++generation;
        open.set(dialog, id);
        const initial = hook.read(params + 64, "pointer");
        const request: PromptRequest = {
            kind: "keyboard",
            title: string(params, 1),
            text: string(params + 32, 2),
            initialText: initial ? hook.readUtf16(initial) : "",
            maxLength: hook.read(params + 72, "u32"),
            error: null,
            buttons: [{ label: "OK", role: "accept" }, { label: "Cancel", role: "reject" }],
        };
        hook.thread(() => answer(dialog, id, request));
    });
    const closed = hook.patch(slot(CLOSE), ["pointer", "i32"], "void", ([dialog]) => {
        open.delete(dialog);
        return hook.next;
    });
    hook.log(`patched RPCS3's on-screen keyboard: ${created && closed}`);
}
