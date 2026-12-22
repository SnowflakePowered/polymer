import type { HookApi, HookChannel } from "polymer:hook";

export function shift(hook: HookApi, channel?: HookChannel) {
    const user32 = hook.module("user32.dll");
    if (!channel || !user32) return hook.log("user32 or the plugin channel is missing; the Shift hook is disabled");
    let held = false;
    channel.handle((request) => {
        held = request[0] === 1;
    });
    const query = ([key]: number[]) => held && (key === 0x10 || key === 0xa0) ? -128 : hook.next;
    const hooked = ["GetKeyState", "GetAsyncKeyState"].map((name) => {
        const address = hook.symbol(user32, name);
        return address !== 0n && hook.intercept(address, ["i32"], "i32", query);
    });
    hook.log(`Shift hook installed: ${hooked.join(", ")}`);
}
