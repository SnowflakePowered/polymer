import { credentials } from "polymer:credentials";
import { caches, config, installed } from "polymer:plugin";
import { Channel } from "polymer:channel";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { graphicsApis, osIdentifier } from "polymer:sys";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@0.1.2";
import type {
    ConfigurationResult, DirectoryResource, EmulatorLaunchArgs, FileEntry, GraphicsHook, Package, PauseResumeContext,
    QuitContext, StateContext, Storage, UserConfiguration,
} from "polymer:api";
import { android } from "pkg:hooks/android/android.ts";
import androidInput from "pkg:hooks/android/input.toml";
import pcsx2Codec from "pkg:codecs/pcsx2.ts";

type Options = {
    gs: { renderer: number, upscale_multiplier: number },
    speedhacks: { ee_cycle_rate: number },
    framerate: { nominal_scalar: number },
    memory_cards: { slot1_enable: boolean },
    achievements: { enabled: boolean, challenge_mode: boolean, host: string },
    achievements_secrets: { username: string, token: string },
};

const PACKAGE = "com.armsx2";
const QUICK_RESUME_SLOT = 10;
const BOOT_DEADLINE_MS = 60_000;
const STATE_DEADLINE_MS = 25_000;

let script: Channel | null = null;
let paused = false;

class ArmSx2 {
    static async send(channel: Channel | null, message: object): Promise<boolean> {
        if (!channel) throw new Error("ARMSX2 is not running");
        return (await channel.request(new TextEncoder().encode(JSON.stringify(message))))[0] === 1;
    }

    static async until(channel: Channel | null, message: object, deadlineMs: number, failure: string): Promise<void> {
        const deadline = Date.now() + deadlineMs;
        while (!await ArmSx2.send(channel, message)) {
            if (Date.now() >= deadline) throw new Error(failure);
            await new Promise(resolve => setTimeout(resolve, 250));
        }
    }

    /** Saves to `slot` with the game running, since ARMSX2 refuses while a memory card write is unfinished. */
    static async save(slot: number): Promise<void> {
        const resume = paused;
        if (resume) await ArmSx2.send(script, { paused: false });
        try {
            await ArmSx2.until(script, { save: slot }, STATE_DEADLINE_MS, `ARMSX2 did not save state ${slot}`);
        } finally {
            if (resume) await ArmSx2.send(script, { paused: true });
        }
    }

    static slot(slot: number): number {
        if (!Number.isInteger(slot) || slot < 0 || slot + 1 >= QUICK_RESUME_SLOT) {
            throw new RangeError(`ARMSX2 save-state slot ${slot} is outside the supported range`);
        }
        return slot + 1;
    }

    static async quickResume(directory: DirectoryResource): Promise<FileEntry> {
        for await (const entry of directory) {
            if (entry.kind === "file" && entry.name.endsWith(`.${QUICK_RESUME_SLOT}.p2s`)) return entry;
        }
        throw new Error("ARMSX2 did not write a quick resume state");
    }
}

const runtime = new EmulatorUpdates({
    name: "ARMSX2",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "stable"),
    connect,
    download,
    unarchive,
    Job,
});

export const onPluginLoad = () => runtime.ready();

const updates = runtime.callbacks("armsx2");

export const onCheckUpdates: typeof updates.onCheckUpdates = async function* (query) {
    if (!installed) yield* updates.onCheckUpdates(query);
};

export const onFetchUpdate = updates.onFetchUpdate;

const GRAPHICS_APIS = ([
    { hook: "vulkan", label: "Vulkan", value: 14 },
    { hook: "opengl", label: "OpenGL", value: 12 },
] satisfies { hook: GraphicsHook, label: string, value: number }[]).filter(api => graphicsApis.includes(api.hook));

const MAX_RESOLUTION = 8;

const CPU_CLOCKS = [
    { key: "100", label: "100% (Default)", value: 0 },
    { key: "130", label: "130%", value: 1 },
    { key: "180", label: "180%", value: 2 },
    { key: "300", label: "300%", value: 3 },
];

function graphicsApi(configuration?: UserConfiguration) {
    return GRAPHICS_APIS.find(api => api.hook === configuration?.graphics?.api) ?? GRAPHICS_APIS[0];
}

function cpuClock(configuration?: UserConfiguration) {
    return CPU_CLOCKS.find(clock => clock.key === configuration?.cpu?.clock) ?? CPU_CLOCKS[0];
}

function integer(value: unknown, fallback: number, min: number, max: number): number {
    return typeof value === "number" && Number.isInteger(value) ? Math.min(max, Math.max(min, value)) : fallback;
}

export const onConfigure = (_pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
    schema: "armsx2/v1",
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
            choices: Array.from({ length: MAX_RESOLUTION }, (_, index) => ({ key: String(index + 1), label: `${640 * (index + 1)}×${448 * (index + 1)}` })),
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
            type: "select",
            default: CPU_CLOCKS[0].key,
            choices: CPU_CLOCKS.map(clock => ({ key: clock.key, label: clock.label })),
        }],
    }, {
        key: "achievements",
        title: "Achievements",
        options: [{
            key: "retroachievements",
            title: "RetroAchievements",
            description: "Earn achievements with your RetroAchievements account.",
            type: "bool",
            default: false,
            credentials: ["retroachievements"],
        }],
    }],
    values: {
        graphics: {
            api: graphicsApi(userConfiguration)?.hook ?? null,
            resolution: integer(userConfiguration?.graphics?.resolution, 1, 1, MAX_RESOLUTION),
            frameLimit: integer(userConfiguration?.graphics?.frameLimit, 100, 50, 150),
        },
        cpu: { clock: cpuClock(userConfiguration).key },
        achievements: { retroachievements: userConfiguration?.achievements?.retroachievements === true },
    },
});

export const onLaunch = async (args: EmulatorLaunchArgs<Options, Readonly<{ mem1?: Storage }>>) => {
    const fs = args.filesystem;
    const bios = (await args.firmwareStore.list()).find(entry => entry.platform === "SONY_PS2" && entry.byteLength === 4 * 1024 * 1024);
    if (!bios) {
        throw new Error("ARMSX2 requires a PS2 BIOS. Import a PS2 BIOS file into Polymer, then launch again.");
    }

    let apk: DirectoryResource | FileEntry = installed?.apk ?? await runtime.launch();
    if (apk.kind === "directory") {
        for await (const entry of apk) {
            if (entry.kind === "file" && /\.apk$/i.test(entry.name)) apk = entry;
        }
    }
    const data = `/android/external/files/guests/${installed?.name ?? PACKAGE}`;
    fs.mount("/ARMSX2.apk", apk, { mode: "rx" });
    fs.mount("/android");
    fs.mount("/android/data", caches.android, { mode: "rwx" });
    fs.mount("/android/data/shared_prefs");
    fs.mount(`${data}/bios/bios.bin`, await args.firmwareStore.open(bios.label), { mode: "r" });
    if (args.storage.mem1) {
        fs.mount(`${data}/memcards/Mcd001.ps2`, args.storage.mem1, String(config.memory_card_format) === "raw"
            ? { mode: "rwx" }
            : { mode: "rwx", format: pcsx2Codec });
    }
    fs.mount(`${data}/sstates`, args.saveStates.directory, { mode: "rwx" });
    const game = fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });

    const options = args.configuration.options();
    options.gs.renderer = graphicsApi(args.userConfiguration).value;
    options.gs.upscale_multiplier = integer(args.userConfiguration?.graphics?.resolution, 1, 1, MAX_RESOLUTION);
    options.speedhacks.ee_cycle_rate = cpuClock(args.userConfiguration).value;
    options.framerate.nominal_scalar = integer(args.userConfiguration?.graphics?.frameLimit, 100, 50, 150) / 100;
    options.memory_cards.slot1_enable = Boolean(args.storage.mem1);
    const account = args.retroAchievements && await credentials.get("retroachievements");
    options.achievements.enabled = Boolean(account);
    if (args.retroAchievements && account) {
        options.achievements.challenge_mode = account.options.hardcore === true;
        options.achievements.host = args.retroAchievements.host;
        options.achievements_secrets.username = account.username;
        options.achievements_secrets.token = account.secrets.token;
    }
    const { "PCSX2-Android.ini": settings, "achievements.ini": secrets } = args.configuration.render();
    fs.mount(`${data}/PCSX2-Android.ini`, settings, { mode: "rw" });
    fs.mount(`${data}/achievements.ini`, secrets, { mode: "rw" });

    paused = false;
    const channel = script = new Channel();
    const quickResume = args.saveStates.quickResume;
    if (quickResume) {
        fs.mount("/QuickResume");
        const state = fs.mount("/QuickResume/state.p2s", quickResume.state, { mode: "r" });
        ArmSx2.until(channel, { resume: state }, BOOT_DEADLINE_MS, "the quick resume state did not load")
            .catch(error => console.error(`polymer armsx2: ${error}`));
    }
    return {
        command: fs.path("/ARMSX2.apk"),
        intent: { activity: "com.armsx2.Main", extras: { path: game } },
        hooks: { graphics: [graphicsApi(args.userConfiguration).hook], input: [], scripts: [{ script: android, input: androidInput, channel }] },
        surfaces: [{ index: 0, resolution: [640, 448] }],
        quickResume,
    };
};

export const onPauseResume = async ({ pauseState }: PauseResumeContext) => {
    paused = pauseState === "pause";
    if (!await ArmSx2.send(script, { paused })) throw new Error(`ARMSX2 could not ${pauseState} the game`);
};

export const onStateSave = ({ slot }: StateContext) => ArmSx2.save(ArmSx2.slot(slot));

export const onStateResume = async ({ slot }: StateContext) => {
    if (!await ArmSx2.send(script, { load: ArmSx2.slot(slot) })) throw new Error(`ARMSX2 did not load state ${slot}`);
};

export const onQuit = async ({ directory }: QuitContext) => {
    await ArmSx2.save(QUICK_RESUME_SLOT);
    return await ArmSx2.quickResume(directory);
};

export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch, onPauseResume, onStateSave, onStateResume, onQuit };
