import { caches, installed, EmulatorNotInstalledError } from "polymer:plugin";
import { Channel } from "polymer:channel";
import type {
    BatteryStorage, ConfigurationResult, DirectoryResource, EmulatorLaunchArgs, FileEntry, Package, PauseResumeContext, QuitContext,
    StateContext, UserConfiguration,
} from "polymer:api";
import { android } from "pkg:hooks/android/android.ts";
import androidInput from "pkg:hooks/android/input.toml";

type Options = {
    system: { path: string },
    settings: { hires_3d: boolean },
};

const QUICK_RESUME_SLOT = 8;
const SAVE_DEADLINE_MS = 25_000;
const BOOT_DEADLINE_MS = 60_000;

let script: Channel | null = null;
let files = { native: "", stored: "" };

class DraStic {
    static async send(message: object): Promise<boolean> {
        if (!script) throw new Error("DraStic is not running");
        return (await script.request(new TextEncoder().encode(JSON.stringify(message))))[0] === 1;
    }

    static slot(slot: number): number {
        if (!Number.isInteger(slot) || slot < 0 || slot >= QUICK_RESUME_SLOT) {
            throw new RangeError(`DraStic save-state slot ${slot} is outside the supported range`);
        }
        return slot;
    }

    static async until(message: object, deadlineMs: number, failure: string): Promise<void> {
        const deadline = Date.now() + deadlineMs;
        while (!await DraStic.send(message)) {
            if (Date.now() >= deadline) throw new Error(failure);
            await new Promise(resolve => setTimeout(resolve, 100));
        }
    }

    static async load(slot: number, stored: string): Promise<void> {
        if (!await DraStic.send({ load: slot, native: `${files.native}_${slot}.dss`, stored })) {
            throw new Error(`DraStic did not load state ${slot}`);
        }
    }

    static async save(slot: number, directory: DirectoryResource): Promise<FileEntry> {
        const native = `${files.native}_${slot}.dss`;
        const stored = `${files.stored}_${slot}.dss`;
        if (!await DraStic.send({ save: slot, native })) throw new Error(`DraStic did not save state ${slot}`);
        await DraStic.until({ store: native, stored }, SAVE_DEADLINE_MS, `DraStic did not write state ${slot}`);
        for await (const entry of directory) {
            if (entry.kind === "file" && stored.endsWith(`/${entry.name}`)) return entry;
        }
        throw new Error(`DraStic did not write state ${slot}`);
    }
}

export const onConfigure = (_pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
    schema: "drastic/v1",
    groups: [{
        key: "graphics",
        title: "Graphics",
        options: [{
            key: "highResolution",
            title: "High-Resolution 3D Rendering",
            description: "Render 3D graphics at twice the console's native resolution.",
            type: "bool",
            default: false,
        }],
    }],
    values: { graphics: { highResolution: userConfiguration?.graphics?.highResolution === true } },
});

export const onLaunch = async (args: EmulatorLaunchArgs<Options, BatteryStorage>) => {
    if (!installed) throw new EmulatorNotInstalledError("com.dsemu.drastic", "Install DraStic, then launch again.");
    const fs = args.filesystem;
    const directory = `guests/${installed.name}/files/DraStic`;
    const system = `/android/data/${directory}`;
    fs.mount("/DraStic.apk", installed.apk, { mode: "rx" });
    fs.mount("/android");
    fs.mount("/android/data", caches.android, { mode: "rwx" });
    fs.mount("/android/data/shared_prefs");
    const savestates = fs.mount(`${system}/savestates`);
    const states = fs.mount("/States", args.saveStates.directory, { mode: "rwx" });
    const game = fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });
    const stem = game.split("/").at(-1)!.replace(/\.[^.]+$/, "");
    if (args.storage.battery) fs.mount(`${system}/backup/${stem}.sav`, args.storage.battery, { mode: "rw" });
    const quickResume = args.saveStates.quickResume;
    files = { native: `${savestates}/${stem}`, stored: `${states}/${stem}` };

    const options = args.configuration.options();
    const root = `/data/user/0/gg.polymer.frontend/${directory.slice(0, directory.lastIndexOf("/"))}`;
    options.system.path = `/fp${root.length}${root}/DraStic`;
    options.settings.hires_3d = args.userConfiguration?.graphics?.highResolution === true;
    const { "pads.ini": _pads, ...preferences } = args.configuration.render();
    for (const [name, bytes] of Object.entries(preferences)) {
        fs.mount(`/android/data/shared_prefs/${name}`, bytes, { mode: "rw" });
    }

    script = new Channel();
    if (quickResume) {
        const state = fs.mount("/QuickResume/state.dss", quickResume.state, { mode: "r" });
        DraStic.until({ running: true }, BOOT_DEADLINE_MS, "the quick resume state did not load")
            .then(() => DraStic.load(QUICK_RESUME_SLOT, state))
            .catch(error => console.error(`polymer drastic: ${error}`));
    }
    return {
        command: fs.path("/DraStic.apk"),
        intent: { activity: "com.dsemu.drastic.DraSticActivity", extras: { GAMEPATH: `/sf${game}` } },
        hooks: { graphics: ["opengl" as const], input: [], scripts: [{ script: android, input: androidInput, channel: script }] },
        surfaces: [{ index: 0, resolution: [512, 192] }],
        quickResume,
    };
};

export const onPauseResume = async ({ pauseState }: PauseResumeContext) => {
    if (!await DraStic.send({ paused: pauseState === "pause" })) throw new Error(`DraStic could not ${pauseState} the game`);
};

export const onStateSave = ({ slot, directory }: StateContext) => DraStic.save(DraStic.slot(slot), directory);

export const onStateResume = ({ slot }: StateContext) => DraStic.load(DraStic.slot(slot), `${files.stored}_${slot}.dss`);

export const onQuit = ({ directory }: QuitContext) => DraStic.save(QUICK_RESUME_SLOT, directory);

export default { onConfigure, onLaunch, onPauseResume, onStateSave, onStateResume, onQuit };
