import type { HookApi, HookChannel } from "polymer:hook";

/**
 * Drives ARMSX3 through its core: Polymer's pads become its overlay pads, and a request on `channel` names an
 * action, `{ paused }` or `{ suspend }`, which writes a state and stops the game. The reply is `[1]` once done,
 * or `[0]` when no game runs.
 */
export function android(hook: HookApi, channel?: HookChannel) {
    const java = hook.java!;
    const CORE = "com.armsx3.core.ARMSX3";
    const RUNNING = 3;
    const PAUSED = 4;
    const DIGITAL1: Record<number, number> = {
        19: 0x10, 20: 0x40, 21: 0x80, 22: 0x20, 106: 0x02, 107: 0x04, 108: 0x08, 109: 0x01, 110: 0x100,
    };
    const DIGITAL2: Record<number, number> = {
        96: 0x40, 97: 0x20, 99: 0x80, 100: 0x10, 102: 0x04, 103: 0x08, 104: 0x01, 105: 0x02,
    };
    /** Each stick axis's place in the pad's left and right X and Y. */
    const STICKS: Record<number, number> = { 0: 0, 1: 1, 11: 2, 14: 3 };
    /** Each trigger axis's button and its place in the pad's twelve pressures. */
    const TRIGGERS: Record<number, { bit: number, pressure: number }> = {
        17: { bit: 0x01, pressure: 10 },
        18: { bit: 0x02, pressure: 11 },
    };
    const pads = Array.from({ length: 4 }, () => ({
        digital1: 0, digital2: 0, sticks: [128, 128, 128, 128], pressures: new Array<number>(12).fill(0),
    }));
    let core: any;

    const instance = () => core ??= java.field(CORE, "instance", `L${CORE.replaceAll(".", "/")};`);
    const press = (bits: number, bit: number, down: boolean) => down ? bits | bit : bits & ~bit;

    hook.input!((event) => {
        if (event.kind !== "button" && event.kind !== "axis") return;
        const pad = pads[event.player];
        if (!pad) return;
        if (event.kind === "button") {
            pad.digital1 = press(pad.digital1, DIGITAL1[event.keyCode] ?? 0, event.down);
            pad.digital2 = press(pad.digital2, DIGITAL2[event.keyCode] ?? 0, event.down);
        } else if (event.axis in STICKS) {
            pad.sticks[STICKS[event.axis]] = Math.round(127.5 + event.value * 127.5);
        } else if (event.axis in TRIGGERS) {
            const { bit, pressure } = TRIGGERS[event.axis];
            pad.digital2 = press(pad.digital2, bit, event.value > 0);
            pad.pressures[pressure] = Math.round(event.value * 255);
            java.call(instance(), "overlayPadPressure", "(I[I)Z", event.player, pad.pressures);
        }
        java.call(instance(), "overlayPadData", "(IIIIIII)Z", event.player, pad.digital1, pad.digital2, ...pad.sticks);
    });

    channel?.handle((request) => {
        const { paused, suspend } = JSON.parse(String.fromCharCode(...request));
        const state = java.call(instance(), "getState", "()I");
        let done = state === RUNNING || state === PAUSED;
        if (done && suspend) done = java.call(instance(), "saveState", "()Z");
        else if (done) java.call(instance(), paused ? "pause" : "resume", "()V");
        return new Uint8Array([done ? 1 : 0]);
    });
}
