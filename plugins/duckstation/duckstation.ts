import { credentials } from "polymer:credentials";
import { sha256 } from "jsr:@noble/hashes@^2.4.0/sha2.js";
import { cbc } from "jsr:@noble/ciphers@^2.4.0/aes.js";
import { caches, config, installed, EmulatorNotInstalledError } from "polymer:plugin";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { graphicsApis, osIdentifier } from "polymer:sys";
import { unarchive, zipText } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@0.1.1";
import { qtDialogs } from "jsr:@polymer-fe/qt-dialogs@^0.2.0";
import type {
    Actions, ConfigurationResult, DirectoryResource, DiscChangeContext, EmulatorLaunchArgs, FileEntry, Package, PauseResumeContext,
    QuitContext, StateContext, Storage, GraphicsHook, UserConfiguration,
} from "polymer:api";
import { HotkeyParser } from "pkg:hotkeys.ts";
import { android } from "pkg:hooks/android/android.ts";
import androidInput from "pkg:hooks/android/input.toml";
import { actions as actionHooks } from "pkg:hooks/actions.ts";
import { Channel } from "polymer:channel";

const isLinux = osIdentifier.startsWith("linux-");
const isAndroid = osIdentifier.startsWith("android-");

type Options = {
        cheats: { enable_cheats: boolean },
        cheevos: { enabled: boolean, challenge_mode: boolean },
        retroachievements: { username: string, token: string, login_timestamp: string, host: string },
        main: {
            settings_version: number,
            setup_wizard_incomplete: boolean,
            confirm_power_off: boolean,
            save_state_on_exit: boolean,
            pause_on_focus_loss: boolean,
            emulation_speed: number,
        },
        display: { vsync: boolean },
        touchscreen_controller: { view: string },
        bios: {
            search_directory: string,
            path_ntscu: string,
            patch_fast_boot: boolean,
        },
        folders: {
            cache: string,
            cheats: string,
            game_settings: string,
            input_profiles: string,
            patches: string,
            save_states: string,
            screenshots: string,
            textures: string,
            user_resources: string,
        },
        memorycards: {
            card1_type: string,
            card1_path: string,
            card2_type: string,
            directory: string,
            fast_forward_access: boolean,
        },
        logging: {
            log_level: string,
            log_to_console: boolean,
            log_to_file: boolean,
            memory_card: boolean,
            system: boolean,
        },
        input_sources: { sdl: boolean },
        gamelist: { recursive_paths: string },
        autoupdater: { check_at_startup: boolean },
        texturereplacements: { enable_texture_replacements: boolean, enable_vram_write_replacements: boolean },
        gpu: { enable_texture_cache: boolean, resolution_scale: number, renderer: string },
        cpu: { overclock_enable: boolean, overclock_numerator: number, overclock_denominator: number },
};

let currentDisc = 0;
/** Where each disc of the launch set is mounted, as DuckStation opens it. */
let discPaths: string[] = [];
let paused = false;
let script: Channel | null = null;

/** Runs one of the plugin's actions: through the hook script where there is one, otherwise through its hotkey. */
async function activate(actions: Actions, name: string, pause?: boolean): Promise<void> {
    if (script && (await script.request(new TextEncoder().encode(JSON.stringify({ action: name, paused: pause }))))[0] !== 0) return;
    const action = actions[name];
    if (!action) throw new Error(`DuckStation action '${name}' is unavailable`);
    action.activate();
}

const QUICK_RESUME_SLOT = 10;

class StateSlots {
    static async save(actions: Actions, directory: DirectoryResource, slot: number): Promise<FileEntry> {
        await StateSlots.remove(directory, slot);
        if (script && !isAndroid) return await StateSlots.await(actions, directory, slot);
        const resume = paused;
        if (resume) await activate(actions, "pause", false);
        try {
            return await StateSlots.await(actions, directory, slot);
        } finally {
            if (resume) await activate(actions, "pause", true);
        }
    }

    static native(slot: number): number {
        if (!Number.isInteger(slot) || slot < 0 || slot + 1 >= QUICK_RESUME_SLOT) {
            throw new RangeError(`DuckStation save-state slot ${slot} is outside the supported range`);
        }
        return slot + 1;
    }

    static activate(actions: Actions, operation: "load" | "save", slot: number): Promise<void> {
        return activate(actions, `${operation}_state_${slot}`);
    }

    static async remove(directory: DirectoryResource, slot: number): Promise<void> {
        for await (const entry of directory) {
            if (entry.kind === "file" && entry.name.toLowerCase().endsWith(`_${slot}.sav`)) {
                await directory.remove(entry.name);
            }
        }
    }

    static async await(actions: Actions, directory: DirectoryResource, slot: number): Promise<FileEntry> {
        const deadline = Date.now() + 25_000;
        let retry = 0;
        do {
            if (Date.now() >= retry) {
                await StateSlots.activate(actions, "save", slot);
                retry = Date.now() + 1_000;
            }
            for await (const entry of directory) {
                if (entry.kind === "file" && entry.name.toLowerCase().endsWith(`_${slot}.sav`)) return entry;
            }
            await new Promise(resolve => setTimeout(resolve, 50));
        } while (Date.now() < deadline);
        throw new Error(`DuckStation did not create save-state slot ${slot}`);
    }
}

const runtime = new EmulatorUpdates({
    name: "DuckStation",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "stable"),
    connect,
    download,
    unarchive,
    Job,
});

export const onPluginLoad = () => runtime.ready();

const updates = runtime.callbacks("duckstation");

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
    schema: "duckstation/v1",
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
            choices: Array.from({ length: MAX_RESOLUTION }, (_, index) => ({ key: String(index + 1), label: `${320 * (index + 1)}×${240 * (index + 1)}` })),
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
        cpu: { clock: cpuClock(userConfiguration) },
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
    { hook: "d3d11", label: "Direct3D 11", value: "D3D11" },
    { hook: "d3d12", label: "Direct3D 12", value: "D3D12" },
    { hook: "metal", label: "Metal", value: "Metal" },
    { hook: "vulkan", label: "Vulkan", value: "Vulkan" },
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

const MAX_CPU_CLOCK = 400;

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

function encryptLoginToken(token: string, username: string): string {
    let key = sha256(new TextEncoder().encode(username));
    for (let round = 0; round < 100; round++) key = sha256(key);
    const bytes = new TextEncoder().encode(token);
    const padded = new Uint8Array(Math.ceil(bytes.length / 16) * 16);
    padded.set(bytes);
    const encrypted: Uint8Array = cbc(key.subarray(0, 16), key.subarray(16, 32), { disablePadding: true }).encrypt(padded);
    return btoa(String.fromCharCode(...encrypted));
}

export const onLaunch = async (args: EmulatorLaunchArgs<Options, Readonly<{ card1?: Storage, card2?: Storage }>>) => {
    const biosFiles = (await args.firmwareStore.list()).filter(entry => entry.platform === "SONY_PSX");
    if (biosFiles.length === 0) {
        throw new Error("DuckStation requires a PlayStation BIOS. Drag and drop a PlayStation BIOS file into Polymer, then launch again.");
    }
    const path = (virtualPath: string) => args.filesystem.path(virtualPath);

    if (isAndroid && !installed) throw new EmulatorNotInstalledError("com.github.stenzek.duckstation", "Install DuckStation from Google Play, then launch again.");
    let duckstation: DirectoryResource | FileEntry = installed?.apk ?? await runtime.launch();
    if (isLinux && duckstation.kind === "directory") {
        for await (const entry of duckstation) {
            if (entry.kind === "file" && /\.appimage$/i.test(entry.name)) duckstation = entry;
        }
    }
    if (isAndroid) {
        args.filesystem.mount("/DuckStation.apk", duckstation, { mode: "rx" });
        args.filesystem.mount("/android");
        args.filesystem.mount("/android/data", caches.android, { mode: "rwx" });
    } else {
        args.filesystem.mount("/DuckStation", duckstation, { mode: "rx" });
        args.filesystem.mount("/DuckStation/portable.txt", new Uint8Array(), { mode: "r" });
        args.filesystem.mount("/DuckStation/duckstation.log", new Uint8Array(), { mode: "rw" });
    }
    if (args.storage.card1) {
        args.filesystem.mount("/User/memcards/polymer.mcd", args.storage.card1, {
            mode: "rw",
        });
    } else {
        args.filesystem.mount("/User/memcards");
    }
    args.filesystem.mount("/User/savestates", args.saveStates.directory, { mode: "rwx" });
    for (const [index, bios] of biosFiles.entries()) {
        const file = await args.firmwareStore.open(bios.label);
        args.filesystem.mount(`/User/bios/bios-${index}.bin`, file, { mode: "r" });
    }
    discPaths = args.launchSet.length > 1
        ? args.launchSet.map((disc, index) => args.filesystem.mount(`/Game/Disc${index}`, disc.package, { mode: "rx" }))
        : [args.filesystem.mount("/Game", args.launchSet[0].package, { mode: "rx" })];
    currentDisc = args.initialDiscIndex;
    paused = false;

    const options = args.configuration.options();
    options.main.settings_version = 3;
    options.gpu.resolution_scale = internalResolution(args.userConfiguration);
    options.gpu.renderer = graphicsApi(args.userConfiguration).value;
    options.cpu.overclock_enable = cpuClock(args.userConfiguration) !== 100;
    options.cpu.overclock_numerator = cpuClock(args.userConfiguration);
    options.cpu.overclock_denominator = 100;
    options.main.setup_wizard_incomplete = false;
    options.main.confirm_power_off = false;
    options.main.save_state_on_exit = false;
    options.main.pause_on_focus_loss = false;
    options.main.emulation_speed = frameLimit(args.userConfiguration) / 100;
    options.display.vsync = args.userConfiguration?.graphics?.vsync === true;
    options.bios.search_directory = path("/User/bios");
    // Let DuckStation choose from the installed BIOS files by region and compatibility.
    options.bios.path_ntscu = "";
    options.bios.patch_fast_boot = true;
    options.folders.cache = path("/User/cache");
    options.folders.cheats = path("/User/cheats");
    options.folders.game_settings = path("/User/gamesettings");
    options.folders.input_profiles = path("/User/inputprofiles");
    options.folders.patches = path("/User/patches");
    options.folders.save_states = path("/User/savestates");
    options.folders.screenshots = path("/User/screenshots");
    for (const mod of args.mods) if (mod.format === "duckstation.textures") {
        args.filesystem.mount("/User/textures/" + mod.title + "/replacements", mod.root, { mode: "rx" });
        options.texturereplacements.enable_texture_replacements = true;
        options.texturereplacements.enable_vram_write_replacements = true;
        options.gpu.enable_texture_cache = true;
    }
    options.folders.textures = path("/User/textures");
    if (!isAndroid) options.folders.user_resources = path("/DuckStation/resources");
    options.memorycards.card1_type = args.storage.card1 ? "Shared" : "None";
    options.memorycards.card1_path = "polymer.mcd";
    options.memorycards.card2_type = "None";
    options.memorycards.directory = path("/User/memcards");
    options.memorycards.fast_forward_access = false;
    options.logging.log_level = "Info";
    options.logging.log_to_console = false;
    options.logging.log_to_file = true;
    options.logging.memory_card = true;
    options.logging.system = true;
    options.input_sources.sdl = true;
    options.gamelist.recursive_paths = path("/Game");
    options.autoupdater.check_at_startup = false;
    const account = args.retroAchievements && await credentials.get("retroachievements");
    options.cheevos.enabled = Boolean(account);
    if (args.retroAchievements && account) {
        options.cheevos.challenge_mode = args.retroAchievements.hardcore;
        options.retroachievements.username = account.username;
        options.retroachievements.token = encryptLoginToken(account.secrets.token, account.username);
        options.retroachievements.login_timestamp = String(Math.floor(Date.now() / 1000));
        options.retroachievements.host = args.retroAchievements.host;
    }
    if (isAndroid) options.touchscreen_controller.view = "none";
    const settings = args.configuration.render(isAndroid ? { format: "preferences" } : undefined)["settings.ini"];
    if (!settings) throw new TypeError("DuckStation configuration did not render settings.ini");
    if (isAndroid) args.filesystem.mount(`/android/data/shared_prefs`);
    args.filesystem.mount(isAndroid ? `/android/data/shared_prefs/${installed!.name}_preferences.xml` : "/DuckStation/settings.ini", settings, { mode: "rw" });
    const quickResume = args.saveStates.quickResume;
    const state = quickResume ? args.filesystem.mount("/QuickResume/state.sav", quickResume.state, { mode: "r" }) : null;
    script = null;
    if (isAndroid) {
        const channel = script = new Channel();
        const extras = { bootPath: discPaths[args.initialDiscIndex] };
        return {
            command: path("/DuckStation.apk"),
            intent: {
                activity: "com.github.stenzek.duckstation.EmulationActivity",
                extras: state ? { ...extras, saveStatePath: state } : extras,
            },
            hooks: { graphics: [graphicsApi(args.userConfiguration).hook], input: [], scripts: [{ script: android, input: androidInput, channel }] },
            surfaces: [{ index: 0, resolution: [320, 240] }],
            quickResume,
        };
    }
    script = isLinux ? null : new Channel();
    const argv = ["-fastboot"];
    if (state) argv.push("-statefile", state);
    argv.push("--", discPaths[args.initialDiscIndex]);
    return {
        command: path(isLinux ? "/DuckStation/usr/bin/duckstation-qt" : "/DuckStation/duckstation-qt-x64-ReleaseLTCG.exe"),
        workingDirectory: args.filesystem.path("/DuckStation"),
        env: isLinux ? [["APPIMAGE", path("/DuckStation/DuckStation.AppImage")]] : [
            ["USERPROFILE", args.filesystem.path("/User")],
            ["APPDATA", args.filesystem.path("/User/AppData/Roaming")],
            ["LOCALAPPDATA", args.filesystem.path("/User/AppData/Local")],
            ["TEMP", args.filesystem.path("/User/Temp")],
            ["TMP", args.filesystem.path("/User/Temp")],
        ],
        argv,
        isolate: true,
        hooks: { graphics: [graphicsApi(args.userConfiguration).hook], input: ["sdl3"], scripts: script ? [qtDialogs, { script: actionHooks, channel: script }] : [qtDialogs] },
        surfaces: [{ index: 0, resolution: [320, 240] }],
        quickResume,
    };
};

export const onParseHotkey = (expression: string) => HotkeyParser.parse(expression);

export const onPauseResume = (context: PauseResumeContext) => {
    paused = context.pauseState === "pause";
    return activate(context.actions, "pause", paused);
};

export const onDiscChange = async (context: DiscChangeContext) => {
    const steps = context.index - currentDisc;
    currentDisc = context.index;
    const request = new TextEncoder().encode(JSON.stringify({ action: `disc_${context.index}`, discs: context.launchSet.length, path: discPaths[context.index] }));
    if (script && (await script.request(request))[0] !== 0) return;
    for (let press = 0; press < Math.abs(steps); press++) await activate(context.actions, steps > 0 ? "next_disc" : "previous_disc");
};

export const onStateSave = async (context: StateContext) => {
    await StateSlots.save(context.actions, context.directory, StateSlots.native(context.slot));
};

export const onStateResume = (context: StateContext) => StateSlots.activate(context.actions, "load", StateSlots.native(context.slot));

export const onQuit = (context: QuitContext) => StateSlots.save(context.actions, context.directory, QUICK_RESUME_SLOT);

export default {
    onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch, onParseHotkey, onPauseResume, onDiscChange, onStateSave, onStateResume, onQuit,
};

export async function databaseCodes({ game }: Pick<import("polymer:api").CodeListArgs, "game">) {
    const active = await runtime.active();
    if (!active || !game.serial) return {};
    const result: Record<string, unknown[]> = {};
    for (const kind of ["patches", "cheats"]) {
        const archive = caches.runtime.open(active.name + "/resources/" + kind + ".zip", { read: true });
        try {
            const files = await zipText(archive, game.serial);
            result[kind] = Object.entries(files).flatMap(([path, text]) => {
                const filename = path.split("/").pop()!;
                if (filename.split(/[_.]/)[0].toUpperCase() !== game.serial?.toUpperCase()) return [];
                return parseGroups(text).filter(entry => kind === "cheats" || !/OverrideAspectRatio|EnableWithWidescreen|EnableWithPGXP/i.test(entry.body))
                    .map(entry => ({ ...entry, id: path + "/" + entry.id, source: "bundled", body: "",
                        category: kind === "patches" ? "enhancement" : "cheat", hardcore: "blocked" }));
            });
        } catch (error) { console.warn("Failed to read " + kind, error); }
    }
    return result;
}

export async function listCodes({ file }: import("polymer:api").CodeListArgs) {
    return parseGroups(await file.text());
}

function parseGroups(text: string) {
    return [...text.matchAll(/^\[([^\]\r\n]+)\]\s*([\s\S]*?)(?=^\[|(?![\s\S]))/gm)].map(m => ({
        id: m[1], name: m[1], body: m[2].trim(),
    }));
}

export function applyCodes(args: Parameters<typeof onLaunch>[0]) {
    args.configuration.options().cheats.enable_cheats = true;
    const cheats = args.codes.filter(code => code.source !== "bundled");
    const bundled = args.codes.filter(code => code.source === "bundled");
    const names = cheats.map((_, index) => "Polymer " + index);
    const body = cheats.map((code, i) => "[" + names[i] + "]\n" + code.body).join("\n\n");
    const settings = ["[Cheats]", "EnableCheats = true", ...names.map(name => "Enable = " + name),
        ...bundled.filter(code => code.category === "cheat").map(code => "Enable = " + code.name),
        "[Patches]", ...bundled.filter(code => code.category === "enhancement").map(code => "Enable = " + code.name)].join("\n");
    for (const id of new Set(args.launchSet.map(disc => disc.package.serial))) {
        if (!id || !/^[a-z0-9_.-]+$/i.test(id)) throw new Error("Missing game serial");
        if (cheats.length) args.filesystem.mount("/User/cheats/" + id + ".cht", new TextEncoder().encode(body), { mode: "r" });
        args.filesystem.mount("/User/gamesettings/" + id + ".ini", new TextEncoder().encode(settings), { mode: "r" });
    }
}
