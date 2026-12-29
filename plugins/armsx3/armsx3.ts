import { caches, config, installed } from "polymer:plugin";
import { Channel } from "polymer:channel";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { graphicsApis, osIdentifier } from "polymer:sys";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@0.1.2";
import type { ConfigurationResult, DirEntry, DirectoryResource, EmulatorLaunchArgs, FileEntry, GraphicsHook, Package, PauseResumeContext, QuitContext, SaveCheckpointContext, Storage, UserConfiguration } from "polymer:api";
import { android } from "pkg:hooks/android/android.ts";
import androidInput from "pkg:hooks/android/input.toml";
import { osk } from "pkg:hooks/osk.ts";

type Options = {
    gs: { renderer: number, upscale_multiplier: number },
    vfs: Record<"/dev_hdd0/" | "/dev_flash/" | "/dev_flash2/" | "/dev_flash3/", string>,
};

const PACKAGE = "com.armsx3";
const EXTERNAL = "/storage/emulated/0/Android/data/gg.polymer.frontend";
const SAVESTATE_DEADLINE_MS = 25_000;

let script: Channel | null = null;

class ArmSx3 {
    static async send(message: object): Promise<boolean> {
        if (!script) throw new Error("ARMSX3 is not running");
        return (await script.request(new TextEncoder().encode(JSON.stringify(message))))[0] === 1;
    }
}

class Savestates {
    static matches(entry: DirEntry): entry is FileEntry {
        return entry.kind === "file" && /\.SAVESTAT(\.zst)?$/i.test(entry.name);
    }

    static async find(directory: DirectoryResource): Promise<FileEntry | null> {
        for await (const entry of directory) {
            const found = entry.kind === "directory" ? await Savestates.find(entry) : Savestates.matches(entry) ? entry : null;
            if (found) return found;
        }
        return null;
    }

    static async clear(directory: DirectoryResource): Promise<void> {
        for await (const entry of directory) {
            if (entry.kind === "directory") await Savestates.clear(entry);
            else if (Savestates.matches(entry)) await directory.remove(entry.name);
        }
    }
}

const runtime = new EmulatorUpdates({
    name: "ARMSX3",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "stable"),
    connect,
    download,
    unarchive,
    Job,
});

export const onPluginLoad = () => runtime.ready();

const updates = runtime.callbacks("armsx3");

export const onCheckUpdates: typeof updates.onCheckUpdates = async function* (query) {
    if (!installed) yield* updates.onCheckUpdates(query);
};

export const onFetchUpdate = updates.onFetchUpdate;

const GRAPHICS_APIS = ([
    { hook: "vulkan", label: "Vulkan", value: 14 },
    { hook: "opengl", label: "OpenGL", value: 12 },
] satisfies { hook: GraphicsHook, label: string, value: number }[]).filter(api => graphicsApis.includes(api.hook));

const MAX_RESOLUTION = 3;

function graphicsApi(configuration?: UserConfiguration) {
    return GRAPHICS_APIS.find(api => api.hook === configuration?.graphics?.api) ?? GRAPHICS_APIS[0];
}

function integer(value: unknown, fallback: number, min: number, max: number): number {
    return typeof value === "number" && Number.isInteger(value) ? Math.min(max, Math.max(min, value)) : fallback;
}

export const onConfigure = (_pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
    schema: "armsx3/v1",
    groups: [{
        key: "graphics",
        title: "Graphics",
        options: [{
            key: "api",
            title: "Graphics API",
            type: "select",
            default: GRAPHICS_APIS[0]?.hook ?? null,
            choices: GRAPHICS_APIS.map(api => ({ key: api.hook, label: api.label })),
        }, {
            key: "resolution",
            title: "Internal Resolution",
            description: "Multiple of the console's native resolution.",
            type: "int",
            default: 1,
            min: 1,
            max: MAX_RESOLUTION,
            choices: Array.from({ length: MAX_RESOLUTION }, (_, index) => ({ key: String(index + 1), label: `${1280 * (index + 1)}×${720 * (index + 1)}` })),
        }],
    }],
    values: {
        graphics: {
            api: graphicsApi(userConfiguration)?.hook ?? null,
            resolution: integer(userConfiguration?.graphics?.resolution, 1, 1, MAX_RESOLUTION),
        },
    },
});

export const onLaunch = async (args: EmulatorLaunchArgs<Options, Readonly<{ hdd?: Storage, flash?: Storage }>>) => {
    if (!args.storage.hdd) {
        throw new Error("Select a PlayStation 3 NAND and save repository for the HDD, and install system software before launching ARMSX3.");
    }
    const fs = args.filesystem;
    let apk: DirectoryResource | FileEntry = installed?.apk ?? await runtime.launch();
    if (apk.kind === "directory") {
        for await (const entry of apk) {
            if (entry.kind === "file" && /\.apk$/i.test(entry.name)) apk = entry;
        }
    }
    const files = `/files/guests/${installed?.name ?? PACKAGE}`;
    const data = `/android/external${files}`;
    fs.mount("/ARMSX3.apk", apk, { mode: "rx" });
    fs.mount("/android");
    fs.mount("/android/data", caches.android, { mode: "rwx" });
    fs.mount("/android/data/shared_prefs");
    fs.mount(`${data}/config`);
    fs.mount(`${data}/cache`);
    fs.mount(`${data}/cache/cache`, caches.cache, { mode: "rwx" });
    fs.mount(`${data}/Storage/hdd`, args.storage.hdd, { mode: "rwx" });
    if (args.storage.flash) fs.mount(`${data}/Storage/flash`, args.storage.flash, { mode: "rwx" });
    fs.mount(`${data}/config/savestates`, args.saveStates.directory, { mode: "rwx" });

    const { installed: title, uri } = args.launchSet[0].package;
    if (!title && uri.startsWith("artifact://")) throw new Error("The installed PS3 title has no bootable location.");
    const quickResume = args.saveStates.quickResume;
    const game = title
        ? `${EXTERNAL}${files}/Storage/${title.device}/${title.path}/${title.entrypoint}`
        : fs.mount(`${data}/Game`, args.launchSet[0].package, { mode: "rx" }).replace(fs.path("/android/external"), EXTERNAL);
    const path = quickResume ? fs.mount("/QuickResume/state.SAVESTAT.zst", quickResume.state, { mode: "r" }) : game;

    const options = args.configuration.options();
    const flash = `${EXTERNAL}${files}/Storage/${args.storage.flash ? "flash" : "hdd"}`;
    options.vfs["/dev_hdd0/"] = `${EXTERNAL}${files}/Storage/hdd/dev_hdd0/`;
    options.vfs["/dev_flash/"] = `${flash}/dev_flash/`;
    options.vfs["/dev_flash2/"] = `${flash}/dev_flash2/`;
    options.vfs["/dev_flash3/"] = `${flash}/dev_flash3/`;
    options.gs.renderer = graphicsApi(args.userConfiguration).value;
    options.gs.upscale_multiplier = integer(args.userConfiguration?.graphics?.resolution, 1, 1, MAX_RESOLUTION);
    const { "ARMSX2.xml": preferences, "PCSX2-Android.ini": settings, "config/config.yml": core, "config/vfs.yml": vfs } = args.configuration.render();
    fs.mount("/android/data/shared_prefs/ARMSX2.xml", preferences, { mode: "rw" });
    fs.mount(`${data}/PCSX2-Android.ini`, settings, { mode: "rw" });
    fs.mount(`${data}/config/config.yml`, core, { mode: "rw" });
    fs.mount(`${data}/config/vfs.yml`, vfs, { mode: "rw" });

    script = new Channel();
    return {
        command: fs.path("/ARMSX3.apk"),
        intent: { activity: "com.armsx2.Main", extras: { path } },
        hooks: { graphics: [graphicsApi(args.userConfiguration).hook], input: [], scripts: [osk, { script: android, input: androidInput, channel: script }] },
        surfaces: [{ index: 0, resolution: [1280, 720] }],
        quickResume,
    };
};

export const onSaveCheckpoint = ({ storage, changed }: SaveCheckpointContext) =>
    storage !== "hdd" || !changed.some(({ path }) =>
        path.split("/").some((part) => part.startsWith(".working_") || part.startsWith(".backup_")));

export const onPauseResume = async ({ pauseState }: PauseResumeContext) => {
    if (!await ArmSx3.send({ paused: pauseState === "pause" })) throw new Error(`ARMSX3 could not ${pauseState} the game`);
};

export const onQuit = async ({ directory }: QuitContext) => {
    await Savestates.clear(directory);
    if (!await ArmSx3.send({ suspend: true })) throw new Error("ARMSX3 could not start a savestate");
    const deadline = Date.now() + SAVESTATE_DEADLINE_MS;
    do {
        const saved = await Savestates.find(directory);
        if (saved) return saved;
        await new Promise(resolve => setTimeout(resolve, 100));
    } while (Date.now() < deadline);
    throw new Error("ARMSX3 did not write a savestate");
};

export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch, onPauseResume, onQuit, onSaveCheckpoint };
