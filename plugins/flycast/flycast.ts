import { credentials } from "polymer:credentials";
import { caches, config, installed, EmulatorNotInstalledError } from "polymer:plugin";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { graphicsApis, osIdentifier } from "polymer:sys";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@0.1.1";
import polymerScript from "pkg:polymer.lua";
import { android } from "pkg:hooks/android/android.ts";
import androidInput from "pkg:hooks/android/input.toml";
import { Channel } from "polymer:channel";
import type {
    Actions, ConfigurationResult, DirectoryResource, DiscChangeContext, EmulatorLaunchArgs, FileEntry, Filesystem, GraphicsHook, Package,
    ParsedHotkey, PauseResumeContext, QuitContext, StateContext, Storage, UserConfiguration,
} from "polymer:api";

type Options = {
    runtime: {
        resolution: number, renderer: string, sh4_clock: number, vsync: boolean, savestate_path: string,
        savestate_slot: number, auto_load_state: boolean,
    },
    preferences: { home_directory: string },
    achievements: { enabled: boolean, hardcore: boolean, username: string, token: string, host: string },
};

const DISC_REQUEST = "/Flycast/polymer-disc.txt";
const STATE_REQUEST = "/Flycast/polymer-state.txt";
const QUICK_RESUME_INDEX = 10;
/** The slot Flycast on Android loads the quick-resume state from at boot, apart from the one quitting saves to. */
const RESUME_INDEX = 11;
const BOOT_DEADLINE_MS = 30_000;
const isAndroid = osIdentifier.startsWith("android-");
const STATE_ACK = "polymer-state.done";
const STATE_DEADLINE_MS = 25_000;
let discPaths: string[] = [];
let script: Channel | null = null;

/**
 * Flycast's save states, run by the Android hook script, or elsewhere by polymer.lua, which only runs while the
 * game does, so a paused game resumes around each request.
 */
class StateSlots {
    static paused = false;
    static hardcore = false;
    static sequence = Date.now();

    static index(slot: number): number {
        if (!Number.isInteger(slot) || slot < 0 || slot + 1 >= QUICK_RESUME_INDEX) {
            throw new RangeError(`Flycast save-state slot ${slot} is outside the supported range`);
        }
        return slot + 1;
    }

    static async find(directory: DirectoryResource, name: (entry: string) => boolean): Promise<FileEntry | null> {
        for await (const entry of directory) {
            if (entry.kind === "file" && name(entry.name)) return entry;
        }
        return null;
    }

    static async request(actions: Actions, filesystem: Filesystem, directory: DirectoryResource, operation: "save" | "load", index: number) {
        if (StateSlots.hardcore) throw new Error("Flycast cannot use save states in RetroAchievements hardcore mode");
        if (script) return void await StateSlots.send(script, { action: `${operation}_state_${index}` });
        const request = `${++StateSlots.sequence} ${operation} ${index}`;
        const resume = StateSlots.paused;
        if (resume) actions.pause?.activate();
        try {
            filesystem.mount(STATE_REQUEST, new TextEncoder().encode(request), { mode: "r" });
            filesystem.flush();
            const deadline = Date.now() + STATE_DEADLINE_MS;
            do {
                const ack = await StateSlots.find(directory, name => name === STATE_ACK);
                if (ack && await ack.text() === request) return;
                await new Promise(resolve => setTimeout(resolve, 50));
            } while (Date.now() < deadline);
            throw new Error(`Flycast did not ${operation} state ${index}`);
        } finally {
            if (resume) actions.pause?.activate();
        }
    }

    static send(channel: Channel, message: object): Promise<Uint8Array> {
        return channel.request(new TextEncoder().encode(JSON.stringify(message)));
    }

    /** Starts `path` once Flycast has initialised; its Android activity only starts games it may read through legacy storage. */
    static async boot(channel: Channel, path: string) {
        const deadline = Date.now() + BOOT_DEADLINE_MS;
        while (Date.now() < deadline) {
            if ((await StateSlots.send(channel, { boot: path }))[0] === 1) return;
            await new Promise(resolve => setTimeout(resolve, 250));
        }
        throw new Error("Flycast did not start");
    }

    static async save(actions: Actions, filesystem: Filesystem, directory: DirectoryResource, index: number): Promise<FileEntry> {
        const suffix = `_${index}.state`;
        await StateSlots.request(actions, filesystem, directory, "save", index);
        const state = await StateSlots.find(directory, name => name.endsWith(suffix));
        if (!state) throw new Error(`Flycast did not create save state ${index}`);
        return state;
    }
}

const runtime = new EmulatorUpdates({
    name: "Flycast",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "stable"),
    connect,
    download,
    unarchive,
    Job,
});

export const onPluginLoad = () => runtime.ready();

const updates = runtime.callbacks("flycast");

export const onCheckUpdates: typeof updates.onCheckUpdates = async function* (query) {
    if (!installed) yield* updates.onCheckUpdates(query);
};

export const onFetchUpdate = updates.onFetchUpdate;

const ACHIEVEMENTS_GROUP = {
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
} as const;

export const onConfigure = (_pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
    schema: "flycast/v1",
    groups: [{
        key: "graphics",
        title: "Graphics",
        options: [...(GRAPHICS_APIS.length > 1 ? [GRAPHICS_API_OPTION] : []), {
            key: "resolution",
            title: "Internal Resolution",
            description: "Multiple of the console's native resolution.",
            type: "int",
            default: 1,
            min: 1,
            max: MAX_RESOLUTION,
            choices: Array.from({ length: MAX_RESOLUTION }, (_, index) => ({ key: String(index + 1), label: `${640 * (index + 1)}×${480 * (index + 1)}` })),
        }, {
            key: "vsync",
            title: "VSync",
            description: "Synchronize frames to the display's refresh rate to prevent tearing.",
            type: "bool",
            default: true,
        }],
    }, {
        key: "cpu",
        title: "CPU",
        options: [CPU_CLOCK_OPTION],
    }, ACHIEVEMENTS_GROUP],
    values: {
        graphics: {
            api: graphicsApi(userConfiguration)?.hook ?? null,
            resolution: internalResolution(userConfiguration),
            vsync: userConfiguration?.graphics?.vsync !== false,
        },
        cpu: { clock: cpuClock(userConfiguration) },
        achievements: { retroachievements: userConfiguration?.achievements?.retroachievements === true },
    },
});

const GRAPHICS_APIS = ([
    { hook: "vulkan", label: "Vulkan", value: "Vulkan" },
    { hook: "d3d11", label: "Direct3D 11", value: "DirectX11" },
    { hook: "opengl", label: "OpenGL", value: "OpenGL" },
] satisfies { hook: GraphicsHook, label: string, value: string }[]).filter(api => graphicsApis.includes(api.hook));

const GRAPHICS_API_OPTION = {
    key: "api",
    title: "Graphics API",
    type: "select",
    default: GRAPHICS_APIS[0]?.hook ?? null,
    choices: GRAPHICS_APIS.map(api => ({ key: api.hook, label: api.label })),
} as const;

function graphicsApi(configuration?: UserConfiguration) {
    return GRAPHICS_APIS.find(api => api.hook === configuration?.graphics?.api) ?? GRAPHICS_APIS[0];
}

const MAX_CPU_CLOCK = 150;

const CPU_CLOCK_OPTION = {
    key: "clock",
    title: "CPU Clock",
    description: "Percentage of the console's native CPU speed. Higher values can reduce slowdown but may break some games.",
    type: "int",
    default: 100,
    min: 100,
    max: MAX_CPU_CLOCK,
} as const;

function cpuClock(configuration?: UserConfiguration): number {
    const value = configuration?.cpu?.clock;
    return typeof value === "number" && Number.isInteger(value) ? Math.min(MAX_CPU_CLOCK, Math.max(100, value)) : 100;
}

const MAX_RESOLUTION = 8;

function internalResolution(configuration?: UserConfiguration): number {
    const value = configuration?.graphics?.resolution;
    return typeof value === "number" && Number.isInteger(value) ? Math.min(MAX_RESOLUTION, Math.max(1, value)) : 1;
}

export const onLaunch = async (args: EmulatorLaunchArgs<Options, Readonly<{ vmu?: Storage }>>) => {
    const path = (virtualPath: string) => args.filesystem.path(virtualPath);
    const options = args.configuration.options();

    if (isAndroid) {
        if (!installed) throw new EmulatorNotInstalledError("com.flycast.emulator", "Install Flycast from Google Play, then launch again.");
        args.filesystem.mount("/Flycast.apk", installed.apk, { mode: "rx" });
        args.filesystem.mount("/android");
        args.filesystem.mount("/android/data", caches.android, { mode: "rwx" });
        args.filesystem.mount("/android/data/shared_prefs");
        args.filesystem.mount("/Flycast");
        args.filesystem.mount("/Flycast/data", args.saveStates.directory, { mode: "rwx" });
        options.preferences.home_directory = path("/Flycast");
    } else {
        args.filesystem.mount("/Flycast", await runtime.launch(), { mode: "rx" });
        args.filesystem.mount("/Flycast/data");
    }
    args.filesystem.mount("/Flycast/data/dc_boot.bin", await args.firmwareStore.open("dc_boot.bin"), { mode: "r" });
    if (args.storage.vmu) {
        args.filesystem.mount("/Flycast/data/vmu_save_A1.bin", args.storage.vmu, {
            mode: "rw",
        });
    }
    discPaths = args.launchSet.length > 1
        ? args.launchSet.map((disc, index) => args.filesystem.mount(`/Game/Disc${index}`, disc.package, { mode: "rx" }))
        : [args.filesystem.mount("/Game", args.launchSet[0].package, { mode: "rx" })];
    const gamePath = discPaths[args.initialDiscIndex];
    StateSlots.paused = false;
    StateSlots.hardcore = false;
    const quickResume = args.saveStates.quickResume;
    const stem = gamePath.split(/[\\/]/).pop()!.replace(/\.[^.]*$/, "");
    let savestates = "";
    if (isAndroid) {
        if (quickResume) args.filesystem.mount(`/Flycast/data/${stem}_${RESUME_INDEX}.state`, quickResume.state, { mode: "r" });
        options.runtime.auto_load_state = Boolean(quickResume);
        options.runtime.savestate_slot = RESUME_INDEX;
    } else {
        args.filesystem.mount("/Flycast/flycast.lua", polymerScript, { mode: "r" });
        args.filesystem.mount(DISC_REQUEST, new TextEncoder().encode(gamePath), { mode: "r" });
        args.filesystem.mount(STATE_REQUEST, new TextEncoder().encode("0"), { mode: "r" });
        savestates = args.filesystem.mount("/User/savestates", args.saveStates.directory, { mode: "rwx" });
        if (quickResume) args.filesystem.mount(`/QuickResume/${stem}_${QUICK_RESUME_INDEX}.state`, quickResume.state, { mode: "r" });
        options.runtime.savestate_path = quickResume ? `${savestates};${path("/QuickResume")}` : savestates;
        args.filesystem.mount("/User");
    }
    options.runtime.resolution = 480 * internalResolution(args.userConfiguration);
    options.runtime.renderer = graphicsApi(args.userConfiguration).value;
    options.runtime.sh4_clock = Math.round(2 * cpuClock(args.userConfiguration));
    options.runtime.vsync = args.userConfiguration?.graphics?.vsync !== false;
    const account = args.retroAchievements && await credentials.get("retroachievements");
    const achievements = options.achievements;
    achievements.enabled = Boolean(account);
    if (args.retroAchievements && account) {
        achievements.hardcore = account.options.hardcore === true;
        StateSlots.hardcore = achievements.hardcore;
        achievements.username = account.username;
        achievements.token = account.secrets.token;
        achievements.host = args.retroAchievements.host;
    }
    const { "preferences.xml": preferences, ...files } = args.configuration.render();
    for (const [name, bytes] of Object.entries(files)) {
        args.filesystem.mount(`/Flycast/${name}`, bytes, { mode: "rw" });
    }

    script = null;
    if (isAndroid) {
        args.filesystem.mount(`/android/data/shared_prefs/${installed!.name}_preferences.xml`, preferences, { mode: "rw" });
        const channel = script = new Channel();
        StateSlots.boot(channel, gamePath).catch(error => console.error(`polymer flycast: ${error}`));
        return {
            command: path("/Flycast.apk"),
            intent: { activity: "com.reicast.emulator.NativeGLActivity" },
            hooks: { graphics: [graphicsApi(args.userConfiguration).hook], input: [], scripts: [{ script: android, input: androidInput, channel }] },
            surfaces: [{ index: 0, resolution: [640, 480] }],
            quickResume,
        };
    }
    return {
        command: path("/Flycast/flycast.exe"),
        workingDirectory: args.filesystem.path("/Flycast"),
        env: [
            ["USERPROFILE", args.filesystem.path("/User")],
            ["APPDATA", args.filesystem.path("/User/AppData/Roaming")],
            ["LOCALAPPDATA", args.filesystem.path("/User/AppData/Local")],
            ["TEMP", args.filesystem.path("/User/Temp")],
            ["TMP", args.filesystem.path("/User/Temp")],
            ["POLYMER_DISC_REQUEST", path(DISC_REQUEST)],
            ["POLYMER_STATE_REQUEST", path(STATE_REQUEST)],
            ["POLYMER_STATE_ACK", `${savestates}\\${STATE_ACK}`],
            ...quickResume ? [["POLYMER_RESUME_STATE", String(QUICK_RESUME_INDEX)] as [string, string]] : [],
        ],
        argv: [gamePath],
        isolate: false,
        hooks: { graphics: [graphicsApi(args.userConfiguration).hook], input: ["sdl2"] },
        surfaces: [{ index: 0, resolution: [640, 480], pattern: "Flycast" }],
        quickResume,
    };
};

/** A pause expression is `scancode:btn_pause`, with the SDL scancode of a function key. */
export const onParseHotkey = (expression: string): ParsedHotkey => {
    const scancode = Number(expression.split(":")[0]);
    return { kind: "keyboard", code: `F${scancode - 57}` };
};

export const onPauseResume = async ({ actions, pauseState }: PauseResumeContext) => {
    const paused = pauseState === "pause";
    if (paused === StateSlots.paused) return;
    if (script) await StateSlots.send(script, { action: "pause", paused });
    else actions.pause?.activate();
    StateSlots.paused = paused;
};

export const onStateSave = async ({ actions, filesystem, directory, slot }: StateContext) => {
    await StateSlots.save(actions, filesystem, directory, StateSlots.index(slot));
};

export const onStateResume = ({ actions, filesystem, directory, slot }: StateContext) =>
    StateSlots.request(actions, filesystem, directory, "load", StateSlots.index(slot));

export const onQuit = ({ actions, filesystem, directory }: QuitContext) => StateSlots.save(actions, filesystem, directory, QUICK_RESUME_INDEX);

export const onDiscChange = async (context: DiscChangeContext) => {
    if (script) return void await StateSlots.send(script, { action: `disc_${context.index}`, path: discPaths[context.index] });
    context.filesystem.mount(DISC_REQUEST, new TextEncoder().encode(discPaths[context.index]), { mode: "r" });
    context.filesystem.flush();
};

export default {
    onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch, onParseHotkey, onPauseResume, onDiscChange, onStateSave, onStateResume, onQuit,
};
