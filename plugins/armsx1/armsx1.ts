import { caches, config, installed } from "polymer:plugin";
import { Channel } from "polymer:channel";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { graphicsApis, osIdentifier } from "polymer:sys";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@0.1.2";
import type {
    ConfigurationResult, DirectoryResource, DiscChangeContext, EmulatorLaunchArgs, FileEntry, GraphicsHook, Package, PauseResumeContext,
    QuitContext, StateContext, Storage, UserConfiguration,
} from "polymer:api";
import { android } from "pkg:hooks/android/android.ts";
import androidInput from "pkg:hooks/android/input.toml";

type Options = {
    cpu: { overclock: number },
    runtime: { speed_percent: number },
    video: { gpu_backend: string, internal_scale: number, vsync: boolean },
};

const PACKAGE = "com.nanodata.armsx";
const QUICK_RESUME_SLOT = -1;
/** The slot a quick-resume state is loaded from, apart from the one quitting saves to. */
const RESUME_SLOT = 9;
const RESUME_STATE = `${"0".repeat(64)}-${RESUME_SLOT}.psxlabstate`;
const BOOT_DEADLINE_MS = 60_000;

let discPaths: string[] = [];
let script: Channel | null = null;

class ArmSx1 {
    static async send(channel: Channel | null, message: object): Promise<boolean> {
        if (!channel) throw new Error("ARMSX1 is not running");
        return (await channel.request(new TextEncoder().encode(JSON.stringify(message))))[0] === 1;
    }

    static async request(message: object, failure: string): Promise<void> {
        if (!await ArmSx1.send(script, message)) throw new Error(failure);
    }

    static async resume(channel: Channel): Promise<void> {
        const deadline = Date.now() + BOOT_DEADLINE_MS;
        while (Date.now() < deadline) {
            if (await ArmSx1.send(channel, { load: RESUME_SLOT })) return;
            await new Promise(resolve => setTimeout(resolve, 250));
        }
        throw new Error("ARMSX1 did not load the quick resume state");
    }

    static slot(slot: number): number {
        if (!Number.isInteger(slot) || slot < 0 || slot >= RESUME_SLOT) {
            throw new RangeError(`ARMSX1 save-state slot ${slot} is outside the supported range`);
        }
        return slot;
    }

    static async quickResume(directory: DirectoryResource): Promise<FileEntry> {
        for await (const entry of directory) {
            if (entry.kind === "file" && entry.name.endsWith("-autosave.psxlabstate")) return entry;
        }
        throw new Error("ARMSX1 did not write a quick resume state");
    }
}

const runtime = new EmulatorUpdates({
    name: "ARMSX1",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "stable"),
    connect,
    download,
    unarchive,
    Job,
});

export const onPluginLoad = () => runtime.ready();

const updates = runtime.callbacks("armsx1");

export const onCheckUpdates: typeof updates.onCheckUpdates = async function* (query) {
    if (!installed) yield* updates.onCheckUpdates(query);
};

export const onFetchUpdate = updates.onFetchUpdate;

const GRAPHICS_APIS = ([
    { hook: "vulkan", label: "Vulkan" },
    { hook: "opengl", label: "OpenGL" },
] satisfies { hook: GraphicsHook, label: string }[]).filter(api => graphicsApis.includes(api.hook));

const MAX_RESOLUTION = 8;
const MAX_CPU_CLOCK = 400;

function graphicsApi(configuration?: UserConfiguration) {
    return GRAPHICS_APIS.find(api => api.hook === configuration?.graphics?.api) ?? GRAPHICS_APIS[0];
}

function integer(value: unknown, fallback: number, min: number, max: number): number {
    return typeof value === "number" && Number.isInteger(value) ? Math.min(max, Math.max(min, value)) : fallback;
}

export const onConfigure = (_pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
    schema: "armsx1/v1",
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
            choices: Array.from({ length: MAX_RESOLUTION }, (_, index) => ({ key: String(index + 1), label: `${320 * (index + 1)}×${240 * (index + 1)}` })),
        }, {
            key: "vsync",
            title: "VSync",
            description: "Synchronize frames to the display's refresh rate to prevent tearing.",
            type: "bool",
            default: false,
        }, {
            key: "frameLimit",
            title: "Frame Limiter",
            description: "Percentage of the console's native speed.",
            type: "int",
            default: 100,
            min: 50,
            max: 150,
        }],
    }, {
        key: "cpu",
        title: "CPU",
        options: [{
            key: "clock",
            title: "CPU Clock",
            description: "Percentage of the console's native CPU speed. Higher values can reduce slowdown but may break some games.",
            type: "int",
            default: 100,
            min: 100,
            max: MAX_CPU_CLOCK,
        }],
    }],
    values: {
        graphics: {
            api: graphicsApi(userConfiguration)?.hook ?? null,
            resolution: integer(userConfiguration?.graphics?.resolution, 1, 1, MAX_RESOLUTION),
            vsync: userConfiguration?.graphics?.vsync === true,
            frameLimit: integer(userConfiguration?.graphics?.frameLimit, 100, 50, 150),
        },
        cpu: { clock: integer(userConfiguration?.cpu?.clock, 100, 100, MAX_CPU_CLOCK) },
    },
});

export const onLaunch = async (args: EmulatorLaunchArgs<Options, Readonly<{ card1?: Storage, card2?: Storage }>>) => {
    const fs = args.filesystem;
    const biosFiles = (await args.firmwareStore.list()).filter(entry => entry.platform === "SONY_PSX");
    if (biosFiles.length === 0) {
        throw new Error("ARMSX1 requires a PlayStation BIOS. Import a PlayStation BIOS file into Polymer, then launch again.");
    }

    let apk: DirectoryResource | FileEntry = installed?.apk ?? await runtime.launch();
    if (apk.kind === "directory") {
        for await (const entry of apk) {
            if (entry.kind === "file" && /\.apk$/i.test(entry.name)) apk = entry;
        }
    }
    const name = installed?.name ?? PACKAGE;
    const data = `/android/external/files/guests/${name}`;
    fs.mount("/ARMSX1.apk", apk, { mode: "rx" });
    fs.mount("/android");
    fs.mount("/android/data", caches.android, { mode: "rwx" });
    fs.mount("/android/data/shared_prefs");
    for (const [index, bios] of biosFiles.entries()) {
        fs.mount(`${data}/bios/bios-${index}.bin`, await args.firmwareStore.open(bios.label), { mode: "r" });
    }
    if (args.storage.card1) fs.mount(`${data}/psxlab/cards/card1.mcd`, args.storage.card1, { mode: "rw" });
    if (args.storage.card2) fs.mount(`${data}/psxlab/cards/card2.mcd`, args.storage.card2, { mode: "rw" });
    fs.mount(`${data}/psxlab/states`, args.saveStates.directory, { mode: "rwx" });
    const quickResume = args.saveStates.quickResume;
    if (quickResume) fs.mount(`${data}/psxlab/states/${RESUME_STATE}`, quickResume.state, { mode: "r" });
    discPaths = args.launchSet.length > 1
        ? args.launchSet.map((disc, index) => fs.mount(`/Game/Disc${index}`, disc.package, { mode: "rx" }))
        : [fs.mount("/Game", args.launchSet[0].package, { mode: "rx" })];

    const { graphics, cpu } = args.userConfiguration ?? {};
    const options = args.configuration.options();
    options.video.gpu_backend = graphicsApi(args.userConfiguration).hook;
    options.video.internal_scale = integer(graphics?.resolution, 1, 1, MAX_RESOLUTION);
    options.video.vsync = graphics?.vsync === true;
    options.runtime.speed_percent = integer(graphics?.frameLimit, 100, 50, 150);
    options.cpu.overclock = integer(cpu?.clock, 100, 100, MAX_CPU_CLOCK);
    fs.mount(`/android/data/guests/${name}/files/settings.global.toml`, args.configuration.render()["settings.global.toml"], { mode: "rw" });

    const channel = script = new Channel();
    if (quickResume) ArmSx1.resume(channel).catch(error => console.error(`polymer armsx1: ${error}`));
    return {
        command: fs.path("/ARMSX1.apk"),
        intent: { activity: "com.armsx2.Main", extras: { path: discPaths[args.initialDiscIndex] } },
        hooks: { graphics: [graphicsApi(args.userConfiguration).hook], input: [], scripts: [{ script: android, input: androidInput, channel }] },
        surfaces: [{ index: 0, resolution: [320, 240] }],
        quickResume,
    };
};

export const onPauseResume = ({ pauseState }: PauseResumeContext) =>
    ArmSx1.request({ paused: pauseState === "pause" }, `ARMSX1 could not ${pauseState} the game`);

export const onDiscChange = ({ index }: DiscChangeContext) =>
    ArmSx1.request({ disc: discPaths[index] }, `ARMSX1 did not insert disc ${index + 1}`);

export const onStateSave = ({ slot }: StateContext) =>
    ArmSx1.request({ save: ArmSx1.slot(slot) }, `ARMSX1 did not save state ${slot}`);

export const onStateResume = ({ slot }: StateContext) =>
    ArmSx1.request({ load: ArmSx1.slot(slot) }, `ARMSX1 did not load state ${slot}`);

export const onQuit = async ({ directory }: QuitContext) => {
    await ArmSx1.request({ save: QUICK_RESUME_SLOT }, "ARMSX1 did not save a quick resume state");
    return await ArmSx1.quickResume(directory);
};

export default {
    onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch, onPauseResume, onDiscChange, onStateSave, onStateResume, onQuit,
};
