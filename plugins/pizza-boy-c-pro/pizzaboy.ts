import { caches, installed, EmulatorNotInstalledError } from "polymer:plugin";
import { Channel } from "polymer:channel";
import type {
    BatteryStorage, ConfigurationResult, DirectoryResource, EmulatorLaunchArgs, FileEntry, Package, PauseResumeContext, QuitContext,
    StateContext, UserConfiguration,
} from "polymer:api";
import { android } from "pkg:hooks/android/android.ts";
import androidInput from "pkg:hooks/android/input.toml";
import { GROUPS, Settings, type Options } from "pkg:settings.ts";

const QUICK_RESUME_SLOT = 9;
const BOOT_DEADLINE_MS = 60_000;
const SAVE_DEADLINE_MS = 25_000;

let script: Channel | null = null;
let files = { native: "", stored: "" };

class PizzaBoy {
    static async send(message: object): Promise<boolean> {
        if (!script) throw new Error("Pizza Boy C Pro is not running");
        return (await script.request(new TextEncoder().encode(JSON.stringify(message))))[0] === 1;
    }

    static slot(slot: number): number {
        if (!Number.isInteger(slot) || slot < 0 || slot >= QUICK_RESUME_SLOT) {
            throw new RangeError(`Pizza Boy C Pro save-state slot ${slot} is outside the supported range`);
        }
        return slot;
    }

    static async until(message: object, deadlineMs: number, failure: string): Promise<void> {
        const deadline = Date.now() + deadlineMs;
        while (!await PizzaBoy.send(message)) {
            if (Date.now() >= deadline) throw new Error(failure);
            await new Promise(resolve => setTimeout(resolve, 100));
        }
    }

    static async load(slot: number, stored: string): Promise<void> {
        if (!await PizzaBoy.send({ load: slot, native: `${files.native}.${slot}.stat`, stored })) {
            throw new Error(`Pizza Boy C Pro did not load state ${slot}`);
        }
    }

    static async save(slot: number, directory: DirectoryResource): Promise<FileEntry> {
        const native = `${files.native}.${slot}.stat`;
        const stored = `${files.stored}.${slot}.stat`;
        const failure = `Pizza Boy C Pro did not write state ${slot}`;
        if (!await PizzaBoy.send({ save: slot, native })) throw new Error(failure);
        await PizzaBoy.until({ store: native, stored }, SAVE_DEADLINE_MS, failure);
        for await (const entry of directory) {
            if (entry.kind === "file" && stored.endsWith(`/${entry.name}`)) return entry;
        }
        throw new Error(failure);
    }
}

export const onConfigure = (_pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
    schema: "pizza-boy-c-pro/v1",
    groups: GROUPS,
    values: Settings.values(GROUPS, userConfiguration),
});

export const onLaunch = async (args: EmulatorLaunchArgs<Options, BatteryStorage>) => {
    if (!installed) throw new EmulatorNotInstalledError("it.dbtecno.pizzaboypro", "Install Pizza Boy C Pro, then launch again.");
    const fs = args.filesystem;
    const command = fs.mount("/PizzaBoy.apk", installed.apk, { mode: "rx" });
    const external = `/android/external/files/guests/${installed.name}`;
    fs.mount("/android/data", caches.data, { mode: "rwx" });
    fs.mount("/android/data/shared_prefs");
    fs.mount(external, caches.files, { mode: "rwx" });
    const states = fs.mount("/States", args.saveStates.directory, { mode: "rwx" });
    const game = fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });
    const name = game.split("/").at(-1)!;
    if (args.storage.battery) fs.mount(`${external}/pizzaboy/save/${name.replace(/\.[^.]+$/, ".sav")}`, args.storage.battery, { mode: "rw" });
    files = { native: fs.path(`${external}/pizzaboy/save/${name}`), stored: `${states}/${name}` };

    const options = args.configuration.options();
    Settings.apply(options, GROUPS, args.userConfiguration);
    if (options.emulation.force_dmg) options.emulation.prefer_cgb = options.emulation.support_sgb = false;
    fs.mount(`/android/data/shared_prefs/${installed.name}_preferences.xml`, args.configuration.render()["preferences.xml"], { mode: "rw" });

    script = new Channel();
    const quickResume = args.saveStates.quickResume;
    if (quickResume) {
        const state = fs.mount("/QuickResume/state.stat", quickResume.state, { mode: "r" });
        PizzaBoy.until({}, BOOT_DEADLINE_MS, "the game did not start")
            .then(() => PizzaBoy.load(QUICK_RESUME_SLOT, state))
            .catch(error => console.error(`polymer pizza-boy-c-pro: ${error}`));
    }
    return {
        command,
        intent: { activity: "it.dbtecno.pizzaboypro.MainActivity", extras: { rom_uri: `content://gg.polymer.frontend.documents/document/${encodeURIComponent(game)}` } },
        hooks: { graphics: ["opengl" as const], input: [], scripts: [{ script: android, input: androidInput, channel: script }] },
        surfaces: [{ index: 0, resolution: [160, 144] }],
        quickResume,
    };
};

export const onPauseResume = async ({ pauseState }: PauseResumeContext) => {
    if (!await PizzaBoy.send({ paused: pauseState === "pause" })) throw new Error(`Pizza Boy C Pro could not ${pauseState} the game`);
};

export const onStateSave = ({ slot, directory }: StateContext) => PizzaBoy.save(PizzaBoy.slot(slot), directory);

export const onStateResume = ({ slot }: StateContext) => PizzaBoy.load(PizzaBoy.slot(slot), `${files.stored}.${slot}.stat`);

export const onQuit = ({ directory }: QuitContext) => PizzaBoy.save(QUICK_RESUME_SLOT, directory);

export default { onConfigure, onLaunch, onPauseResume, onStateSave, onStateResume, onQuit };
