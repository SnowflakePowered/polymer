import { caches, config, installed } from "polymer:plugin";
import { Channel } from "polymer:channel";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { osIdentifier } from "polymer:sys";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@0.1.2";
import type {
    BatteryStorage, ConfigurationResult, DirectoryResource, EmulatorLaunchArgs, FileEntry, Package, PauseResumeContext, QuitContext,
    StateContext, UserConfiguration,
} from "polymer:api";
import { android } from "pkg:hooks/android/android.ts";
import androidInput from "pkg:hooks/android/input.toml";

type Options = {
    settings: { internal_resolution: number },
};

const PACKAGE = "com.seedlessds.app";
const QUICK_RESUME_SLOT = 9;
/** The slot a quick-resume state is loaded from, apart from the one quitting saves to. */
const RESUME_SLOT = 10;
const SAVE_DEADLINE_MS = 25_000;
/** SeedlessDS's 3D scales, in the order its setting numbers them. */
const SCALES = [1, 2, 4, 8, 3, 5, 6, 7];

let script: Channel | null = null;

class SeedlessDs {
    static async send(message: object): Promise<boolean> {
        if (!script) throw new Error("SeedlessDS is not running");
        return (await script.request(new TextEncoder().encode(JSON.stringify(message))))[0] === 1;
    }

    static async resolution() {
        if (!script) return undefined;
        const [stacked] = await script.request(new Uint8Array([0]));
        return stacked ? [256, 384] as const : [512, 192] as const;
    }

    static slot(slot: number): number {
        if (!Number.isInteger(slot) || slot < 0 || slot >= QUICK_RESUME_SLOT) {
            throw new RangeError(`SeedlessDS save-state slot ${slot} is outside the supported range`);
        }
        return slot;
    }

    static async find(directory: DirectoryResource, slot: number): Promise<FileEntry | null> {
        for await (const entry of directory) {
            if (entry.kind === "file" && entry.name.endsWith(`_${slot}.dss`)) return entry;
        }
        return null;
    }

    static async save(slot: number, directory: DirectoryResource): Promise<FileEntry> {
        const previous = await SeedlessDs.find(directory, slot);
        if (previous) await directory.remove(previous.name);
        if (!await SeedlessDs.send({ save: slot })) throw new Error(`SeedlessDS did not save state ${slot}`);
        const deadline = Date.now() + SAVE_DEADLINE_MS;
        do {
            const saved = await SeedlessDs.send({ saved: true }) && await SeedlessDs.find(directory, slot);
            if (saved) return saved;
            await new Promise(resolve => setTimeout(resolve, 100));
        } while (Date.now() < deadline);
        throw new Error(`SeedlessDS did not write state ${slot}`);
    }
}

const runtime = new EmulatorUpdates({
    name: "SeedlessDS",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "stable"),
    connect,
    download,
    unarchive,
    Job,
});

export const onPluginLoad = () => runtime.ready();

const updates = runtime.callbacks("seedlessds");

export const onCheckUpdates: typeof updates.onCheckUpdates = async function* (query) {
    if (!installed) yield* updates.onCheckUpdates(query);
};

export const onFetchUpdate = updates.onFetchUpdate;

function internalResolution(configuration?: UserConfiguration): number {
    const value = configuration?.graphics?.resolution;
    return typeof value === "number" && SCALES.includes(value) ? value : 1;
}

export const onConfigure = (_pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
    schema: "seedlessds/v1",
    groups: [{
        key: "graphics",
        title: "Graphics",
        options: [{
            key: "resolution",
            title: "Internal Resolution",
            description: "Multiple of the console's native resolution.",
            type: "int",
            default: 1,
            min: 1,
            max: SCALES.length,
            choices: SCALES.map((_, index) => ({ key: String(index + 1), label: `${256 * (index + 1)}×${192 * (index + 1)}` })),
        }],
    }],
    values: { graphics: { resolution: internalResolution(userConfiguration) } },
});

export const onLaunch = async (args: EmulatorLaunchArgs<Options, BatteryStorage>) => {
    const fs = args.filesystem;
    let apk: DirectoryResource | FileEntry = installed?.apk ?? await runtime.launch();
    if (apk.kind === "directory") {
        for await (const entry of apk) {
            if (entry.kind === "file" && /\.apk$/i.test(entry.name)) apk = entry;
        }
    }
    const user = `/android/data/guests/${installed?.name ?? PACKAGE}/files/SeedlessDS/user`;
    fs.mount("/SeedlessDS.apk", apk, { mode: "rx" });
    fs.mount("/android");
    fs.mount("/android/data", caches.android, { mode: "rwx" });
    fs.mount("/android/data/shared_prefs");
    fs.mount(`${user}/savestates`, args.saveStates.directory, { mode: "rwx" });
    const game = fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });
    const stem = game.split("/").at(-1)!.replace(/\.[^.]+$/, "");
    if (args.storage.battery) fs.mount(`${user}/backup/${stem}.sav`, args.storage.battery, { mode: "rw" });
    const quickResume = args.saveStates.quickResume;
    if (quickResume) fs.mount(`${user}/savestates/${stem}_${RESUME_SLOT}.dss`, quickResume.state, { mode: "r" });

    const options = args.configuration.options();
    options.settings.internal_resolution = SCALES.indexOf(internalResolution(args.userConfiguration));
    fs.mount("/android/data/shared_prefs/seedless_config.xml", args.configuration.render()["seedless_config.xml"], { mode: "rw" });

    script = new Channel();
    return {
        command: fs.path("/SeedlessDS.apk"),
        intent: {
            activity: "com.seedlessds.app.emu.GameActivity",
            extras: { rom_path: game, load_slot: quickResume ? RESUME_SLOT : -1 },
        },
        hooks: { graphics: ["opengl" as const], input: [], scripts: [{ script: android, input: androidInput, channel: script }] },
        surfaces: [{ index: 0, resolution: SeedlessDs.resolution }],
        quickResume,
    };
};

export const onPauseResume = async ({ pauseState }: PauseResumeContext) => {
    if (!await SeedlessDs.send({ paused: pauseState === "pause" })) throw new Error(`SeedlessDS could not ${pauseState} the game`);
};

export const onStateSave = ({ slot, directory }: StateContext) => SeedlessDs.save(SeedlessDs.slot(slot), directory);

export const onStateResume = async ({ slot }: StateContext) => {
    if (!await SeedlessDs.send({ load: SeedlessDs.slot(slot) })) throw new Error(`SeedlessDS did not load state ${slot}`);
};

export const onQuit = ({ directory }: QuitContext) => SeedlessDs.save(QUICK_RESUME_SLOT, directory);

export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch, onPauseResume, onStateSave, onStateResume, onQuit };
