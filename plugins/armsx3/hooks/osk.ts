import type { HookApi, PromptRequest } from "polymer:hook";

/**
 * Answers the on-screen keyboard ARMSX3's core draws with Polymer's prompt. The core is opened by path after the
 * script starts, so its keyboard is hooked once that returns.
 */
export function osk(hook: HookApi) {
    const CORE = "com.armsx3.core.ARMSX3";
    const CREATE = 0;
    const SET_TEXT = 3;
    const CLOSE = 4;
    const CONFIRM = 0;
    const CANCEL = 1;
    const STRING = 24n;
    const open = new Map<bigint, number>();
    let generation = 0;

    const string = (address: bigint, unit: 1 | 2) => {
        const tag = hook.read(address, "u32") & 0xff;
        const long = (tag & 1) === 1;
        const size = long ? Number(hook.read(address + 8n, "pointer")) : tag >>> 1;
        const data = long ? hook.read(address + 16n, "pointer") : address + BigInt(unit);
        return unit === 1 ? hook.readUtf8(data, size) : hook.readUtf16(data, size);
    };

    const patch = () => {
        const base = hook.vtables(hook.module("libarmsx3-core.so"), "N3rsx8overlays10osk_dialogE").find((entry) => entry.offset !== 0);
        if (base === undefined) return hook.log("ARMSX3's on-screen keyboard was not found");
        const slot = (index: number) => base.address + BigInt(index * 8);
        const setText = hook.read(slot(SET_TEXT), "pointer");
        const close = hook.read(slot(CLOSE), "pointer");

        const answer = async (dialog: bigint, id: number, request: PromptRequest) => {
            const reply = await hook.prompt(request);
            if (open.get(dialog) !== id) return;
            open.delete(dialog);
            if (reply.button !== 0) return hook.call(close, "void", dialog, CANCEL);
            const text = reply.text ?? "";
            const units = hook.utf16(text);
            const value = hook.alloc(Number(STRING));
            hook.write(value, "pointer", (text.length + 1) | 1);
            hook.write(value + 8n, "pointer", text.length);
            hook.write(value + 16n, "pointer", units);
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
        hook.log(`patched ARMSX3's on-screen keyboard: ${created && closed}`);
    };

    hook.java!.field(CORE, "instance", `L${CORE.replaceAll(".", "/")};`);
    const openLibrary = hook.symbol(hook.module("libarmsx3-jni.so"), "Java_com_armsx3_core_ARMSX3_openLibrary");
    const intercepted = hook.intercept(openLibrary, ["pointer", "pointer", "pointer"], "bool", (args, load) => {
        const loaded = load(...args);
        if (loaded) patch();
        return loaded;
    });
    if (!intercepted) throw new Error("ARMSX3's core cannot be awaited");
}
