import { caches, installed, EmulatorNotInstalledError } from "polymer:plugin";
import { Channel } from "polymer:channel";
import type {
    BatteryStorage, DirectoryResource, EmulatorLaunchArgs, FileEntry, PauseResumeContext, QuitContext, StateContext,
} from "polymer:api";
import { android } from "pkg:hooks/android/android.ts";
import androidInput from "pkg:hooks/android/input.toml";

const MAX_SLOTS = 9;
const QUICK_RESUME_SLOT = 9;
const BOOT_DEADLINE_MS = 60_000;
const STATE_DEADLINE_MS = 25_000;

let script: Channel | null = null;
let states = "";
let game = "";

class Snes9x {
    static async send(channel: Channel | null, message: object): Promise<boolean> {
        if (!channel) throw new Error("Snes9x EX+ is not running");
        return (await channel.request(new TextEncoder().encode(JSON.stringify({ ...message, game }))))[0] === 1;
    }

    static async until(message: object, deadlineMs: number, failure: string): Promise<void> {
        const deadline = Date.now() + deadlineMs;
        while (!await Snes9x.send(script, message)) {
            if (Date.now() >= deadline) throw new Error(failure);
            await new Promise(resolve => setTimeout(resolve, 100));
        }
    }

    static path(slot: number): string {
        if (!Number.isInteger(slot) || slot < 0 || slot >= MAX_SLOTS) {
            throw new RangeError(`Snes9x EX+ save-state slot ${slot} is outside the supported range`);
        }
        return `${states}_${slot}.frz`;
    }

    static async save(stored: string, directory: DirectoryResource): Promise<FileEntry> {
        const failure = "Snes9x EX+ did not write a state";
        if (!await Snes9x.send(script, { save: true })) throw new Error(failure);
        await Snes9x.until({ store: stored }, STATE_DEADLINE_MS, failure);
        for await (const entry of directory) {
            if (entry.kind === "file" && stored.endsWith(`/${entry.name}`)) return entry;
        }
        throw new Error(failure);
    }
}

export const onLaunch = async (args: EmulatorLaunchArgs<unknown, BatteryStorage>) => {
    if (!installed) throw new EmulatorNotInstalledError("com.explusalpha.Snes9xPlus", "Install Snes9x EX+, then launch again.");
    const fs = args.filesystem;
    fs.mount("/Snes9x.apk", installed.apk, { mode: "rx" });
    fs.mount("/android");
    fs.mount("/android/data", caches.android, { mode: "rwx" });
    const directory = fs.mount("/States", args.saveStates.directory, { mode: "rwx" });
    const rom = fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });
    game = rom.replace(/\.[^./]+$/, "");
    const stem = game.split("/").at(-1)!;
    if (args.storage.battery) fs.mount(`/Game/${stem}.srm`, args.storage.battery, { mode: "rw" });
    states = `${directory}/${stem}`;

    const channel = script = new Channel();
    const quickResume = args.saveStates.quickResume;
    const state = quickResume ? fs.mount("/QuickResume/state.frz", quickResume.state, { mode: "r" }) : null;
    Snes9x.until({ paused: false }, BOOT_DEADLINE_MS, "the game did not start")
        .then(async () => {
            if (state) await Snes9x.send(channel, { load: state });
        })
        .catch(error => console.error(`polymer snes9x-ex-plus: ${error}`));
    return {
        command: fs.path("/Snes9x.apk"),
        intent: {
            activity: "com.imagine.BaseActivity",
            action: "android.intent.action.VIEW",
            data: `file://${encodeURI(rom).replaceAll("#", "%23").replaceAll("?", "%3F")}`,
        },
        hooks: { graphics: ["opengl" as const], input: [], scripts: [{ script: android, input: androidInput, channel }] },
        surfaces: [{ index: 0, resolution: [256, 224] }],
        quickResume,
    };
};

export const onPauseResume = async ({ pauseState }: PauseResumeContext) => {
    if (!await Snes9x.send(script, { paused: pauseState === "pause" })) throw new Error(`Snes9x EX+ could not ${pauseState} the game`);
};

export const onStateSave = ({ slot, directory }: StateContext) => Snes9x.save(Snes9x.path(slot), directory);

export const onStateResume = async ({ slot }: StateContext) => {
    if (!await Snes9x.send(script, { load: Snes9x.path(slot) })) throw new Error(`Snes9x EX+ did not load state ${slot}`);
};

export const onQuit = ({ directory }: QuitContext) => Snes9x.save(`${states}_${QUICK_RESUME_SLOT}.frz`, directory);

export default { onLaunch, onPauseResume, onStateSave, onStateResume, onQuit };
