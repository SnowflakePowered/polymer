import type { HookApi, HookChannel, HookInputDefinition } from "polymer:hook";

/**
 * Drives ARMSX3 through its core: Polymer's pads become its overlay pads, and a request on `channel` names an
 * action, `{ paused }` or `{ suspend }`, which writes a state and stops the game. The reply is `[1]` once done,
 * or `[0]` when no game runs.
 */
export function android(hook: HookApi, channel: HookChannel | undefined, { input }: { input: HookInputDefinition }) {
    const java = hook.java!;
    const CORE = "com.armsx3.core.ARMSX3";
    const RUNNING = 3;
    const PAUSED = 4;
    const pads = Array.from({ length: 4 }, () => ({
        digital1: 0, digital2: 0, sticks: [128, 128, 128, 128], pressures: new Array<number>(12).fill(0),
    }));
    let core: any;

    const instance = () => core ??= java.field(CORE, "instance", `L${CORE.replaceAll(".", "/")};`);
    const press = (bits: number, bit: number, down: boolean) => down ? bits | bit : bits & ~bit;

    hook.input!((event) => {
        if (event.kind !== "control") return;
        const pad = pads[event.player];
        if (!pad) return;
        if (event.group === "digital1" || event.group === "digital2") {
            pad[event.group] = press(pad[event.group], event.id, event.down);
        } else if (event.group === "stick") {
            pad.sticks[event.id] = Math.round(127.5 + event.value * 127.5);
        } else if (event.group === "pressure") {
            pad.pressures[event.id] = Math.round(event.value * 255);
            java.call(instance(), "overlayPadPressure", "(I[I)Z", event.player, pad.pressures);
        }
        java.call(instance(), "overlayPadData", "(IIIIIII)Z", event.player, pad.digital1, pad.digital2, ...pad.sticks);
    }, input);

    let routed: number[] = [];
    instance();
    const rumble = hook.symbol(hook.module("libarmsx3-jni.so"), "Java_com_armsx3_core_ARMSX3_getPadRumble");
    const intercepted = rumble && hook.intercept(rumble, ["pointer", "pointer", "i32"], "i32",
        ([, , player]) => routed.includes(player) ? 0 : hook.next);
    const polling = intercepted && hook.pollRumble?.(pads.length, players => {
        routed = [];
        const levels = pads.map(() => 0);
        if (players.length && java.call(instance(), "getState", "()I") === RUNNING) {
            for (const player of players) levels[player] = java.call(instance(), "getPadRumble", "(I)I", player);
        }
        routed = players;
        return levels;
    });
    if (!polling) hook.log("ARMSX3 rumble unavailable");

    channel?.handle((request) => {
        const { paused, suspend } = JSON.parse(String.fromCharCode(...request));
        const state = java.call(instance(), "getState", "()I");
        let done = state === RUNNING || state === PAUSED;
        if (done && suspend) done = java.call(instance(), "saveState", "()Z");
        else if (done) java.call(instance(), paused ? "pause" : "resume", "()V");
        return new Uint8Array([done ? 1 : 0]);
    });
}
