import { credentials } from "polymer:credentials";
import { caches, config } from "polymer:plugin";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { graphicsApis, osIdentifier } from "polymer:sys";
import { unarchive, zipText } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@0.1.1";
import { qtDialogs } from "jsr:@polymer-fe/qt-dialogs@^0.2.0";
import pcsx2Codec from "pkg:codecs/pcsx2.ts";
import { actions as actionHooks } from "pkg:hooks/actions.ts";
import { Channel } from "polymer:channel";
import type {
    Actions, ConfigurationResult, DirectoryResource, EmulatorLaunchArgs, FileEntry, Package, PauseResumeContext, QuitContext, StateContext, Storage,
    GraphicsHook, UserConfiguration,
} from "polymer:api";
import { HotkeyParser } from "pkg:hotkeys.ts";

type Options = {
        achievements: { enabled: boolean, challenge_mode: boolean },
        retroachievements: { username: string, host: string },
        retroachievements_secrets: { token: string },
        ui: {
            settings_version: number,
            setup_wizard_incomplete: boolean,
            render_to_separate_window: boolean,
            hide_main_window_when_running: boolean,
            double_click_toggles_fullscreen: boolean,
            prompt_on_state_load_save_failure: boolean,
        },
        folders: {
            bios: string,
            snapshots: string,
            savestates: string,
            memory_cards: string,
            logs: string,
            cheats: string,
            game_settings: string,
            patches: string,
            user_resources: string,
            cache: string,
            textures: string,
            input_profiles: string,
            videos: string,
            debugger_layouts: string,
            debugger_settings: string,
        },
        filenames: { bios: string },
        memory_cards: {
            slot1_enable: boolean,
            slot1_filename: string,
            slot2_enable: boolean,
            slot2_filename: string,
        },
        input_sources: { sdl: boolean },
        emucore: { backup_savestate: boolean; enable_cheats: boolean; enable_wide_screen_patches: boolean; enable_no_interlacing_patches: boolean },
        "emucore-gs": { load_texture_replacements: boolean, renderer: number, upscale_multiplier: number, vsync_enable: boolean },
        framerate: { nominal_scalar: number },
        "emucore-speedhacks": { ee_cycle_rate: number },
};

let paused = false;
let script: Channel | null = null;

/** Runs one of the plugin's actions: through the hook script where there is one, otherwise through its hotkey. */
async function activate(actions: Actions, name: string, pause?: boolean): Promise<void> {
    if (script && (await script.request(new TextEncoder().encode(JSON.stringify({ action: name, paused: pause }))))[0] !== 0) return;
    const action = actions[name];
    if (!action) throw new Error(`PCSX2 action '${name}' is unavailable`);
    action.activate();
}

const QUICK_RESUME_SLOT = 10;

class StateSlots {
    static async save(actions: Actions, directory: DirectoryResource, slot: number): Promise<FileEntry> {
        await StateSlots.remove(directory, slot);
        if (script) return await StateSlots.await(actions, directory, slot);
        const resume = paused;
        if (resume) actions.pause?.activate();
        try {
            return await StateSlots.await(actions, directory, slot);
        } finally {
            if (resume) actions.pause?.activate();
        }
    }

    static native(slot: number): number {
        if (!Number.isInteger(slot) || slot < 0 || slot + 1 >= QUICK_RESUME_SLOT) {
            throw new RangeError(`PCSX2 save-state slot ${slot} is outside the supported range`);
        }
        return slot + 1;
    }

    static activate(actions: Actions, operation: "load" | "save", slot: number): Promise<void> {
        return activate(actions, `${operation}_state_${slot}`);
    }

    static suffix(slot: number): string {
        return `.${slot.toString().padStart(2, "0")}.p2s`;
    }

    static async remove(directory: DirectoryResource, slot: number): Promise<void> {
        for await (const entry of directory) {
            if (entry.kind === "file" && entry.name.toLowerCase().endsWith(StateSlots.suffix(slot))) {
                await directory.remove(entry.name);
            }
        }
    }

    static async await(actions: Actions, directory: DirectoryResource, slot: number): Promise<FileEntry> {
        const log = caches.logs.open("emulog.txt");
        const decoder = new TextDecoder();
        const failure = `Failed to save state to slot ${slot}: `;
        let offset = log.size;
        const deadline = Date.now() + 25_000;
        let retry = 0;
        do {
            if (log.size > offset) {
                const bytes = await log.read(offset, log.size - offset);
                const written = bytes.indexOf(0) < 0 ? bytes : bytes.subarray(0, bytes.indexOf(0));
                const end = written.lastIndexOf(10) + 1;
                offset += end;
                const line = decoder.decode(written.subarray(0, end)).split("\n").find(line => line.includes(failure) && !line.includes("memory card is busy"));
                if (line) throw new Error(`PCSX2 ${line.slice(line.indexOf(failure)).trim()}`);
            }
            if (Date.now() >= retry) {
                await StateSlots.activate(actions, "save", slot);
                retry = Date.now() + 1_000;
            }
            for await (const entry of directory) {
                if (entry.kind === "file" && entry.name.toLowerCase().endsWith(StateSlots.suffix(slot))) return entry;
            }
            await new Promise(resolve => setTimeout(resolve, 50));
        } while (Date.now() < deadline);
        throw new Error(`PCSX2 did not create save-state slot ${slot}`);
    }
}

const runtime = new EmulatorUpdates({
    name: "PCSX2",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "stable"),
    connect,
    download,
    unarchive,
    Job,
});

export const onPluginLoad = () => runtime.ready();

export const { onCheckUpdates, onFetchUpdate } = runtime.callbacks("pcsx2");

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
    schema: "pcsx2/v1",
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
            choices: Array.from({ length: MAX_RESOLUTION }, (_, index) => ({ key: String(index + 1), label: `${640 * (index + 1)}×${448 * (index + 1)}` })),
        }, VSYNC_OPTION, FRAME_LIMIT_OPTION],
    }, {
        key: "cpu",
        title: "CPU",
        options: [CPU_CLOCK_OPTION],
    }, ACHIEVEMENTS_GROUP],
    values: {
        graphics: {
            api: graphicsApi(userConfiguration)?.hook ?? null,
            resolution: internalResolution(userConfiguration),
            vsync: userConfiguration?.graphics?.vsync === true,
            frameLimit: frameLimit(userConfiguration),
        },
        cpu: { clock: cpuClock(userConfiguration).key },
        achievements: { retroachievements: userConfiguration?.achievements?.retroachievements === true },
    },
});

const VSYNC_OPTION = {
    key: "vsync",
    title: "VSync",
    description: "Synchronize frames to the display's refresh rate to prevent tearing.",
    type: "bool",
    default: false,
} as const;

const FRAME_LIMIT_OPTION = {
    key: "frameLimit",
    title: "Frame Limiter",
    description: "Percentage of the console's native speed.",
    type: "int",
    default: 100,
    min: 50,
    max: 150,
} as const;

function frameLimit(configuration?: UserConfiguration): number {
    const value = configuration?.graphics?.frameLimit;
    return typeof value === "number" && Number.isInteger(value) ? Math.min(150, Math.max(50, value)) : 100;
}

const GRAPHICS_APIS = ([
    { hook: "d3d11", label: "Direct3D 11", value: 3 },
    { hook: "d3d12", label: "Direct3D 12", value: 15 },
    { hook: "metal", label: "Metal", value: 17 },
    { hook: "vulkan", label: "Vulkan", value: 14 },
    { hook: "opengl", label: "OpenGL", value: 12 },
] satisfies { hook: GraphicsHook, label: string, value: number }[]).filter(api => graphicsApis.includes(api.hook));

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

const CPU_CLOCKS = [
    { key: "100", label: "100% (Default)", value: 0 },
    { key: "130", label: "130%", value: 1 },
    { key: "180", label: "180%", value: 2 },
    { key: "300", label: "300%", value: 3 },
];

const CPU_CLOCK_OPTION = {
    key: "clock",
    title: "CPU Clock",
    description: "Percentage of the console's native CPU speed. Higher values can reduce slowdown but may break some games.",
    type: "select",
    default: "100",
    choices: CPU_CLOCKS.map(clock => ({ key: clock.key, label: clock.label })),
} as const;

function cpuClock(configuration?: UserConfiguration) {
    return CPU_CLOCKS.find(clock => clock.key === configuration?.cpu?.clock) ?? CPU_CLOCKS[0];
}

const MAX_RESOLUTION = 8;

function internalResolution(configuration?: UserConfiguration): number {
    const value = configuration?.graphics?.resolution;
    return typeof value === "number" && Number.isInteger(value) ? Math.min(MAX_RESOLUTION, Math.max(1, value)) : 1;
}

export const onLaunch = async (args: EmulatorLaunchArgs<Options, Readonly<{ mem1?: Storage, mem2?: Storage }>>) => {
    const bios = (await args.firmwareStore.list()).find(entry =>
        entry.platform === "SONY_PS2" && entry.byteLength === 4 * 1024 * 1024
    );
    if (!bios) {
        throw new Error("PCSX2 requires a PS2 BIOS. Drag and drop a PS2 BIOS file into Polymer, then launch again.");
    }
    const biosFile = await args.firmwareStore.open(bios.label);
    const biosName = "bios.bin";

    // Keep the immutable PCSX2 distribution separate from invocation-local
    // state. Portable mode only needs its fixed `inis/` child to be writable;
    // every configurable data directory is redirected to /User below.
    args.filesystem.mount("/PCSX2", await runtime.launch(), { mode: "rx" });
    args.filesystem.mount("/PCSX2/inis");
    if (args.storage.mem1) {
        args.filesystem.mount("/User/memcards/Mcd001.ps2", args.storage.mem1, String(config.memory_card_format) === "raw"
            ? { mode: "rwx" }
            : { mode: "rwx", format: pcsx2Codec });
    }
    args.filesystem.mount(`/User/bios/${biosName}`, biosFile, { mode: "r" });
    args.filesystem.mount("/User/sstates", args.saveStates.directory, { mode: "rwx" });
    args.filesystem.mount("/User/logs", caches.logs, { mode: "rwx", flush: true });
    const gamePath = args.filesystem.mount("/Game", args.launchSet[0].package, { mode: "rx" });
    paused = false;

    const options = args.configuration.options();
    options.ui.settings_version = 1;
    options.ui.setup_wizard_incomplete = false;
    // Keep the game surface at PCSX2's default 4:3 window size while leaving
    // the main window and its menus available for UI automation.
    options.ui.render_to_separate_window = true;
    options.ui.hide_main_window_when_running = false;
    options.ui.double_click_toggles_fullscreen = false;
    options.ui.prompt_on_state_load_save_failure = false;
    options.folders.bios = args.filesystem.path("/User/bios");
    options.folders.snapshots = args.filesystem.path("/User/snaps");
    options.folders.savestates = args.filesystem.path("/User/sstates");
    options.folders.memory_cards = args.filesystem.path("/User/memcards");
    options.folders.logs = args.filesystem.path("/User/logs");
    options.folders.game_settings = args.filesystem.path("/User/gamesettings");
    options.folders.cheats = args.filesystem.path("/User/cheats");
    options.folders.patches = args.filesystem.path("/User/patches");
    options.folders.user_resources = args.filesystem.path("/User/resources");
    options.folders.cache = args.filesystem.path("/User/cache");
    for (const mod of args.mods) if (mod.format === "pcsx2.textures") {
        args.filesystem.mount("/User/textures/" + mod.title + "/replacements", mod.root, { mode: "rx" });
        options["emucore-gs"].load_texture_replacements = true;
    }
    options.folders.textures = args.filesystem.path("/User/textures");
    options.folders.input_profiles = args.filesystem.path("/User/inputprofiles");
    options.folders.videos = args.filesystem.path("/User/videos");
    options.folders.debugger_layouts = args.filesystem.path("/User/debuggerlayouts");
    options.folders.debugger_settings = args.filesystem.path("/User/debuggersettings");
    options.filenames.bios = biosName;
    options.memory_cards.slot1_enable = true;
    options.memory_cards.slot1_filename = "Mcd001.ps2";
    options.memory_cards.slot2_enable = false;
    options.memory_cards.slot2_filename = "Mcd002.ps2";
    options.input_sources.sdl = true;
    options.emucore.backup_savestate = false;
    options["emucore-gs"].renderer = graphicsApi(args.userConfiguration).value;
    options["emucore-speedhacks"].ee_cycle_rate = cpuClock(args.userConfiguration).value;
    options["emucore-gs"].upscale_multiplier = internalResolution(args.userConfiguration);
    options["emucore-gs"].vsync_enable = args.userConfiguration?.graphics?.vsync === true;
    options.framerate.nominal_scalar = frameLimit(args.userConfiguration) / 100;
    const account = args.retroAchievements && await credentials.get("retroachievements");
    options.achievements.enabled = Boolean(account);
    if (args.retroAchievements && account) {
        options.achievements.challenge_mode = args.retroAchievements.hardcore;
        options.retroachievements.username = account.username;
        options.retroachievements.host = args.retroAchievements.host;
        options.retroachievements_secrets.token = account.secrets.token;
    }
    args.filesystem.mount("/PCSX2", args.configuration, { mode: "rw" });
    const quickResume = args.saveStates.quickResume;
    const argv = ["-portable", "-batch"];
    if (quickResume) {
        argv.push("-statefile", args.filesystem.mount("/QuickResume/state.p2s", quickResume.state, { mode: "r" }));
    }
    argv.push("--", gamePath);
    script = new Channel();

    return {
        command: args.filesystem.path("/PCSX2/pcsx2-qt.exe"),
        workingDirectory: args.filesystem.path("/PCSX2"),
        env: [
            ["USERPROFILE", args.filesystem.path("/User")],
            ["APPDATA", args.filesystem.path("/User/AppData/Roaming")],
            ["LOCALAPPDATA", args.filesystem.path("/User/AppData/Local")],
            ["TEMP", args.filesystem.path("/User/Temp")],
            ["TMP", args.filesystem.path("/User/Temp")],
        ],
        argv,
        isolate: false,
        hooks: { graphics: [graphicsApi(args.userConfiguration).hook], input: ["sdl3"], scripts: [qtDialogs, { script: actionHooks, channel: script }] },

        surfaces: [
            { index: 0, resolution: [640, 448] },
        ],
        quickResume,
    };
};

export const onParseHotkey = (expression: string) => HotkeyParser.parse(expression);

export const onPauseResume = (context: PauseResumeContext) => {
    paused = context.pauseState === "pause";
    return activate(context.actions, "pause", paused);
};

export const onStateSave = async (context: StateContext) => {
    await StateSlots.save(context.actions, context.directory, StateSlots.native(context.slot));
};

export const onStateResume = (context: StateContext) => StateSlots.activate(context.actions, "load", StateSlots.native(context.slot));

export const onQuit = (context: QuitContext) => StateSlots.save(context.actions, context.directory, QUICK_RESUME_SLOT);

export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch, onParseHotkey, onPauseResume, onStateSave, onStateResume, onQuit };

export async function databaseCodes({ game }: Pick<import("polymer:api").CodeListArgs, "game">) {
    const active = await runtime.active();
    if (!active || !game.serial) return {};
    const archive = caches.runtime.open(active.name + "/resources/patches.zip", { read: true });
    const files = await zipText(archive, game.serial + "_");
    const patches = Object.entries(files).flatMap(([path, text]) => {
        const crc = path.match(/_([a-f0-9]{8})[^/]*\.pnach$/i)?.[1].toUpperCase();
        if (!crc) return [];
        return text.split(/(?=^\[[^\]]+\])/m).flatMap(group => {
            const name = group.match(/^\[([^\]\r\n]+)\]/)?.[1];
            if (!name || !/^\s*patch\s*=/im.test(group)) return [];
            return [{ id: path + "/" + name, target: crc, name, body: "", source: "bundled",
                category: "enhancement", hardcore: "blocked" }];
        });
    });
    return { patches };
}

export async function listCodes({ file }: import("polymer:api").CodeListArgs) {
    const crc = file.name.match(/(?:^|_)([0-9a-f]{8})[^/]*\.pnach$/i)?.[1].toUpperCase();
    if (!crc) throw new Error("A PNACH file needs an ELF CRC in the filename");
    const text = await file.text();
    return text.split(/(?=^\[[^\]]+\])/m).flatMap((group, i) => {
        const name = group.match(/^\[([^\]]+)\]/)?.[1] ?? file.name;
        const body = group.split(/\r?\n/).filter(l => /^\s*patch\s*=/i.test(l)).join("\n");
        return body ? [{ id: i + ":" + name, name, target: crc, body }] : [];
    });
}

export function applyCodes(args: Parameters<typeof onLaunch>[0]) {
    const options = args.configuration.options().emucore;
    options.enable_cheats = true;
    options.enable_wide_screen_patches = false;
    options.enable_no_interlacing_patches = false;
    for (const crc of new Set(args.codes.map(code => code.target))) {
        if (!crc || !/^[A-F0-9]{8}$/.test(crc)) throw new Error("Missing cheat CRC");
        const entries = args.codes.filter(code => code.target === crc);
        const cheats = entries.filter(code => code.source !== "bundled");
        const patches = entries.filter(code => code.source === "bundled");
        const names = cheats.map((_, index) => "Polymer " + index);
        const text = cheats.map((code, i) => "[" + names[i] + "]\n" + code.body).join("\n");
        if (cheats.length) args.filesystem.mount("/User/cheats/" + crc + ".pnach", new TextEncoder().encode(text), { mode: "r" });
        const settings = ["[Cheats]", ...names.map(name => "Enable = " + name), "[Patches]", ...patches.map(code => "Enable = " + code.name)];
        const serial = args.launchSet[0].package.serial;
        if (!serial || !/^[a-z0-9_.-]+$/i.test(serial)) throw new Error("Missing game serial");
        args.filesystem.mount("/User/gamesettings/" + serial + "_" + crc + ".ini", new TextEncoder().encode(settings.join("\n")), { mode: "r" });
    }
}
