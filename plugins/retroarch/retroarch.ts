import { Cores, type Core, type CoreUpdate } from "pkg:cores.ts";
import type { UpdateQuery, PluginCacheDirectory } from "polymer:api";
import { credentials } from "polymer:credentials";
import type {
    BatteryStorage, ConfigurationResult, DirectoryResource, EmulatorLaunchArgs, FileEntry, Package, PauseResumeContext, Resolution, UserConfiguration,
} from "polymer:api";
import { caches, config, installed as installedApp } from "polymer:plugin";
import { Channel } from "polymer:channel";
import type { HookApi, HookChannel } from "polymer:hook";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { graphicsApis, osIdentifier } from "polymer:sys";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates, type RuntimeUpdate } from "jsr:@polymer-fe/emulator-updates@0.1.2";
import { android } from "pkg:hooks/android/android.ts";
import androidInput from "pkg:hooks/android/input.toml";

type LaunchArgs = EmulatorLaunchArgs<{
    retroarch: {
        video_driver: string,
        core_options_path: string,
        system_directory: string,
        savefile_directory: string,
        savestate_directory: string,
        log_dir: string,
        libretro_directory: string,
        libretro_info_path: string,
        assets_directory: string,
        cheevos_enable: boolean,
        cheevos_hardcore_mode_enable: boolean,
        cheevos_username: string,
        cheevos_token: string,
        cheevos_custom_host: string,
        input_joypad_driver: string,
        notification_show_autoconfig: boolean,
        [axis: `input_player${number}_${"l2" | "r2"}_axis`]: string,
    },
    core: { pcsx2_bios: string; "mupen64plus-rdp-plugin": string; "mupen64plus-rsp-plugin": string; "mupen64plus-txHiresEnable": string; "mupen64plus-EnableEnhancedHighResStorage": string },
}, BatteryStorage>;
type LaunchOptions = ReturnType<LaunchArgs["configuration"]["options"]>;

const isLinux = osIdentifier.startsWith("linux-");
const isAndroid = osIdentifier.startsWith("android-");
const BOOT_DEADLINE_MS = 60_000;

let script: Channel | null = null;

const mountPs2Bios = async (args: LaunchArgs, options: LaunchOptions) => {
    const bios = (await args.firmwareStore.list()).find(entry =>
        entry.platform === "SONY_PS2" && entry.byteLength === 4 * 1024 * 1024
    );
    if (!bios) {
        throw new Error("LRPS2 requires a PS2 BIOS. Drag and drop a PS2 BIOS file into Polymer, then launch again.");
    }
    args.filesystem.mount("/User/system/pcsx2/memcards");
    args.filesystem.mount("/User/system/pcsx2/bios/bios.bin", await args.firmwareStore.open(bios.label), { mode: "r" });
    options.core.pcsx2_bios = "bios.bin";
};

const swapZTrigger = (_args: LaunchArgs, options: LaunchOptions) => {
    for (let player = 1; player <= 4; player++) {
        options.retroarch[`input_player${player}_l2_axis`] = "+5";
        options.retroarch[`input_player${player}_r2_axis`] = "+4";
    }
};

function geometry(hook: HookApi, channel: HookChannel, { library }: { library: string }) {
    let attached = false;
    let size = new Uint8Array(0);
    channel.handle(request => {
        if (!attached) {
            const module = hook.module(library);
            const avInfo = module && hook.symbol(module, "retro_get_system_av_info");
            if (!avInfo) return size;
            attached = hook.intercept(avInfo, ["pointer"], "void", ([info], original) => {
                original(info);
                if (!info) return;
                const width = hook.read(info, "u32"), height = hook.read(info + 4n, "u32");
                if (width && height && width <= 4096 && height <= 4096) size = new Uint8Array([width, width >> 8, height, height >> 8]);
            });
            if (!attached) throw new Error("Could not observe the libretro video geometry");
        }
        return request[0] ? size : new Uint8Array([1]);
    });
}

function video(core: Core) {
    const channel = new Channel();
    const observe = async () => {
        const deadline = Date.now() + 10_000;
        while (Date.now() < deadline && !(await channel.request(new Uint8Array([0]))).length) {
            await new Promise(resolve => setTimeout(resolve, 10));
        }
    };
    void observe().catch(error => console.warn("RetroArch geometry unavailable", error));
    return {
        hook: { script: geometry, channel, library: core.file },
        resolution: async (): Promise<Resolution | undefined> => {
            const data = await channel.request(new Uint8Array([1]));
            if (data.length !== 4) return undefined;
            const view = new DataView(data.buffer, data.byteOffset, data.byteLength);
            return [view.getUint16(0, true), view.getUint16(2, true)] as const;
        },
    };
}

const launchAndroid = async (args: LaunchArgs, options: LaunchOptions, core: Core, game: string) => {
    const fs = args.filesystem;
    /** RetroArch only loads cores from its own data directory. */
    const cores = `guests/${installedApp?.name ?? "com.retroarch.aarch64"}/cores`;
    let apk: DirectoryResource | FileEntry = installedApp?.apk ?? await runtime.launch();
    if (apk.kind === "directory") {
        for await (const entry of apk) {
            if (entry.kind === "file" && /\.apk$/i.test(entry.name)) apk = entry;
        }
    }
    fs.mount("/RetroArch.apk", apk, { mode: "rx" });
    fs.mount("/android");
    fs.mount(`/android/data/${cores}`, core.directory, { mode: "rx" });
    fs.mount("/Downloads", caches.downloads, { mode: "r" });
    fs.mount("/User/cache");
    options.retroarch.libretro_directory = `/data/user/0/gg.polymer.frontend/${cores}`;
    options.retroarch.libretro_info_path = fs.path("/Downloads/info");
    options.retroarch.notification_show_autoconfig = false;
    options.retroarch.input_joypad_driver = "android";
    for (let player = 1; player <= 4; player++) {
        options.retroarch[`input_player${player}_l2_axis`] = "nul";
        options.retroarch[`input_player${player}_r2_axis`] = "nul";
    }
    for (const [name, bytes] of Object.entries(args.configuration.render({ ini: { quote: "all", spaces: true } }))) {
        fs.mount(`/User/${name}`, bytes, { mode: "rw" });
    }
    const user = fs.path("/User");
    const display = video(core);
    const channel = script = new Channel();
    const start = async () => {
        const deadline = Date.now() + BOOT_DEADLINE_MS;
        while (!await send(channel, { paused: false })) {
            if (Date.now() >= deadline) throw new Error("the game did not start");
            await new Promise(resolve => setTimeout(resolve, 100));
        }
    };
    start().catch(error => console.error(`polymer retroarch: ${error}`));
    return {
        command: fs.path("/RetroArch.apk"),
        intent: {
            activity: "com.retroarch.browser.retroactivity.RetroActivityFuture",
            extras: {
                ROM: game, LIBRETRO: `${options.retroarch.libretro_directory}/${core.file}`, CONFIGFILE: fs.path("/User/retroarch.cfg"), IME: "",
                DATADIR: user, SDCARD: user, EXTERNAL: user, APK: fs.path("/RetroArch.apk"),
            },
        },
        hooks: { graphics: ["vulkan" as const], input: [], scripts: [{ script: android, input: androidInput, channel }, display.hook] },
        surfaces: [{ index: 0, resolution: display.resolution }],
    };
};

const send = async (channel: Channel, message: object) =>
    (await channel.request(new TextEncoder().encode(JSON.stringify(message))))[0] === 1;

const runtime = new EmulatorUpdates({
    name: "RetroArch",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "stable"),
    connect,
    download,
    unarchive,
    Job,
});

export const onPluginLoad = () => runtime.ready();

const contents = runtime.callbacks("retroarch");

export const onImportResource = Cores.import;

export async function* onListResources() {
    for await (const { directory, ...core } of Cores.installed()) yield core;
}

export async function onListPlatforms() {
    const platforms = new Set<string>();
    for await (const core of Cores.installed()) for (const platform of core.platforms) platforms.add(platform);
    return [...platforms];
}

export async function* onCheckUpdates(query: UpdateQuery) {
    if (query.kind === "resource") yield* Cores.index();
    else if (!installedApp) yield* contents.onCheckUpdates(query);
}

export async function onFetchUpdate(candidate: CoreUpdate | RuntimeUpdate,
    context: { directory: PluginCacheDirectory }) {
    if (candidate.kind === "resource") await Cores.install(candidate, context.directory);
    else await contents.onFetchUpdate(candidate);
}

export const onConfigure = async (pkg: Package, userConfiguration?: UserConfiguration): Promise<ConfigurationResult> => {
    const cores = await Cores.forPlatform(pkg.platform);
    if (!cores.length) throw new Error("Install a compatible core in RetroArch resources.");
    const selected = cores.find(core => core.id === userConfiguration?.core?.core);
    return {
        schema: "retroarch/v1",
        groups: [{
            key: "core",
            title: "Core",
            options: [{
                key: "core",
                title: "Core",
                description: "The libretro core that runs this game.",
                type: "select",
                default: "default",
                choices: [
                    { key: "default", label: `Console default (${cores[0].label})` },
                    ...cores.map(core => ({ key: core.id, label: core.label })),
                ],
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
            core: { core: selected?.id ?? "default" },
            achievements: { retroachievements: userConfiguration?.achievements?.retroachievements === true },
        },
    };
};

export const onLaunch = async (args: LaunchArgs) => {
    const cores = await Cores.forPlatform(args.console);
    const requested = args.userConfiguration?.core?.core;
    const textures = args.mods.find(mod => ["gliden64.textures", "gliden64.hts", "gliden64.htc"].includes(mod.format));
    const core = requested && requested !== "default" ? cores.find(item => item.id === requested)
        : textures ? cores.find(item => item.id === "mupen64plus_next") : cores[0];
    if (!core) throw new Error("Install a compatible core in RetroArch resources.");
    const options = args.configuration.options();
    if (!isAndroid) args.filesystem.mount("/RetroArch", await runtime.launch(), { mode: "rx" });
    args.filesystem.mount("/User/saves");
    args.filesystem.mount("/User/states");
    args.filesystem.mount("/User/logs");
    args.filesystem.mount("/User/system");
    const gamePath = args.filesystem.mount("/Game", args.launchSet[0].package, { mode: "rx" });
    if (args.storage.battery) {
        const stem = gamePath.split(/[\\/]/).at(-1)!.replace(/\.[^.]+$/, "");
        args.filesystem.mount(`/User/saves/${stem}.srm`, args.storage.battery, { mode: "rw" });
    }

    if (!isAndroid) args.filesystem.mount("/Core", core.directory, { mode: "rx" });
    if (textures) {
        if (core.id !== "mupen64plus_next" || isAndroid || !graphicsApis.includes("opengl")) {
            throw new Error("GLideN64 textures require Mupen64Plus-Next and desktop OpenGL");
        }
        options.retroarch.video_driver = "glcore";
        options.core["mupen64plus-rdp-plugin"] = "gliden64";
        options.core["mupen64plus-rsp-plugin"] = "hle";
        options.core["mupen64plus-txHiresEnable"] = "True";
        const system = "/User/system/Mupen64plus";
        options.core["mupen64plus-EnableEnhancedHighResStorage"] = textures.format === "gliden64.hts" ? "True" : "False";
        if (textures.root.kind === "file") {
            const extension = textures.format === "gliden64.hts" ? "hts" : "htc";
            args.filesystem.mount(system + "/cache/" + textures.title + "_HIRESTEXTURES." + extension, textures.root, { mode: "r" });
        } else {
            args.filesystem.mount(system + "/hires_texture/" + textures.title, textures.root, { mode: "rx" });
            args.filesystem.mount(system + "/cache", caches.textureCache, { mode: "rw" });
        }
    }
    if (core.id === "pcsx2") await mountPs2Bios(args, options);
    if (args.console === "NINTENDO_N64") swapZTrigger(args, options);

    options.retroarch.core_options_path = args.filesystem.path("/User/core-options.cfg");
    options.retroarch.system_directory = args.filesystem.path("/User/system");
    options.retroarch.savefile_directory = args.filesystem.path("/User/saves");
    options.retroarch.savestate_directory = args.filesystem.path("/User/states");
    options.retroarch.log_dir = args.filesystem.path("/User/logs");
    if (!isAndroid) options.retroarch.libretro_directory = args.filesystem.path("/Core");
    options.retroarch.libretro_info_path = args.filesystem.path("/RetroArch/info");
    options.retroarch.assets_directory = args.filesystem.path("/RetroArch/assets");
    if (isLinux) options.retroarch.input_joypad_driver = "sdl2";
    const account = args.retroAchievements && await credentials.get("retroachievements");
    options.retroarch.cheevos_enable = Boolean(account);
    if (args.retroAchievements && account) {
        options.retroarch.cheevos_hardcore_mode_enable = args.retroAchievements.hardcore;
        options.retroarch.cheevos_username = account.username;
        options.retroarch.cheevos_token = account.secrets.token;
        options.retroarch.cheevos_custom_host = args.retroAchievements.host;
    }
    if (isAndroid) return launchAndroid(args, options, core, gamePath);
    for (const [name, bytes] of Object.entries(args.configuration.render({ ini: { quote: "all", spaces: true } }))) {
        args.filesystem.mount(`/User/${name}`, bytes, { mode: "rw" });
    }

    const display = video(core);
    return {
        command: args.filesystem.path(isLinux ? "/RetroArch/retroarch" : "/RetroArch/retroarch.exe"),
        workingDirectory: args.filesystem.path("/RetroArch"),
        env: isLinux ? [
            ["HOME", args.filesystem.path("/User")],
            ["XDG_CONFIG_HOME", args.filesystem.path("/User/.config")],
        ] : [
            ["USERPROFILE", args.filesystem.path("/User")],
            ["APPDATA", args.filesystem.path("/User/AppData/Roaming")],
            ["LOCALAPPDATA", args.filesystem.path("/User/AppData/Local")],
            ["TEMP", args.filesystem.path("/User/Temp")],
            ["TMP", args.filesystem.path("/User/Temp")],
        ],
        argv: [
            "-c", args.filesystem.path("/User/retroarch.cfg"),
            "-L", args.filesystem.path(`/Core/${core.file}`),
            "--verbose",
            "--log-file", args.filesystem.path(`/User/logs/${core.id}.log`),
            "-f",
            gamePath,
        ],
        isolate: true,
        hooks: { graphics: [textures ? "opengl" : "vulkan"], input: [isLinux ? "sdl3" : "xinput"], scripts: [display.hook] },
        surfaces: [
            { index: 0, pattern: "RetroArch", resolution: display.resolution },
        ],
    };
};

export const onPauseResume = isAndroid ? async ({ pauseState }: PauseResumeContext) => {
    if (!await send(script!, { paused: pauseState === "pause" })) throw new Error(`RetroArch could not ${pauseState} the game`);
} : undefined;

export default {
    onPluginLoad, onCheckUpdates, onFetchUpdate, onImportResource, onListResources, onListPlatforms, onConfigure, onLaunch, onPauseResume,
};
