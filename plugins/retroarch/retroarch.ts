import { credentials } from "polymer:credentials";
import type { ConfigurationResult, EmulatorLaunchArgs, Package, UserConfiguration } from "polymer:api";
import { caches, config } from "polymer:plugin";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { osIdentifier } from "polymer:sys";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@^0.1.0";

type LaunchArgs = EmulatorLaunchArgs<{
    retroarch: {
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
        [axis: `input_player${number}_${"l2" | "r2"}_axis`]: string,
    },
    core: { pcsx2_bios: string },
}>;
type LaunchOptions = ReturnType<LaunchArgs["configuration"]["options"]>;

const isLinux = osIdentifier.startsWith("linux-");
const coreBuilds = isLinux
    ? `linux/${osIdentifier.endsWith("-arm64") ? "aarch64" : "x86_64"}`
    : "windows/x86_64";
const coreSuffix = isLinux ? "so" : "dll";

type Core = Readonly<{
    name: string,
    platforms: readonly string[],
    prepare: (args: LaunchArgs, options: LaunchOptions) => void | Promise<void>,
}>;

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

const CORES: Readonly<Record<string, Core>> = {
    pcsx2: { name: "LRPS2", platforms: ["SONY_PS2"], prepare: mountPs2Bios },
    parallel_n64: { name: "ParaLLEl N64", platforms: ["NINTENDO_N64"], prepare: swapZTrigger },
    mupen64plus_next: { name: "Mupen64Plus-Next", platforms: ["NINTENDO_N64"], prepare: swapZTrigger },
};

const coresFor = (platform: string) => Object.entries(CORES).filter(([, core]) => core.platforms.includes(platform));

const consoleCore = (platform: string) => {
    const chosen = String(config[`core_${platform}`]);
    return CORES[chosen]?.platforms.includes(platform) ? chosen : coresFor(platform)[0][0];
};

const gameCore = (platform: string, userConfiguration?: UserConfiguration) => {
    const chosen = String(userConfiguration?.core?.core);
    return CORES[chosen]?.platforms.includes(platform) ? chosen : undefined;
};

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

export const onUpdateContents = async () => runtime.update([
    await runtime.release("retroarch"),
    ...Object.keys(CORES).map(core => ({
        version: "latest",
        url: `https://buildbot.libretro.com/nightly/${coreBuilds}/latest/${core}_libretro.${coreSuffix}.zip`,
        directory: "cores",
    })),
]);

export const onConfigure = (pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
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
                { key: "default", label: `Console default (${CORES[consoleCore(pkg.platform)].name})` },
                ...coresFor(pkg.platform).map(([key, core]) => ({ key, label: core.name })),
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
        core: { core: gameCore(pkg.platform, userConfiguration) ?? "default" },
        achievements: { retroachievements: userConfiguration?.achievements?.retroachievements === true },
    },
});

export const onLaunch = async (args: LaunchArgs) => {
    const core = gameCore(args.console, args.userConfiguration) ?? consoleCore(args.console);
    const options = args.configuration.options();
    args.filesystem.mount("/RetroArch", await runtime.launch(), { mode: "rx" });
    args.filesystem.mount("/User/saves");
    args.filesystem.mount("/User/states");
    args.filesystem.mount("/User/logs");
    args.filesystem.mount("/User/system");
    const gamePath = args.filesystem.mount("/Game", args.launchSet[0].package, { mode: "rx" });

    await CORES[core].prepare(args, options);

    options.retroarch.core_options_path = args.filesystem.path("/User/core-options.cfg");
    options.retroarch.system_directory = args.filesystem.path("/User/system");
    options.retroarch.savefile_directory = args.filesystem.path("/User/saves");
    options.retroarch.savestate_directory = args.filesystem.path("/User/states");
    options.retroarch.log_dir = args.filesystem.path("/User/logs");
    options.retroarch.libretro_directory = args.filesystem.path("/RetroArch/cores");
    options.retroarch.libretro_info_path = args.filesystem.path("/RetroArch/info");
    options.retroarch.assets_directory = args.filesystem.path("/RetroArch/assets");
    if (isLinux) options.retroarch.input_joypad_driver = "sdl2";
    const account = args.retroAchievements && await credentials.get("retroachievements");
    options.retroarch.cheevos_enable = Boolean(account);
    if (args.retroAchievements && account) {
        options.retroarch.cheevos_hardcore_mode_enable = account.options.hardcore === true;
        options.retroarch.cheevos_username = account.username;
        options.retroarch.cheevos_token = account.secrets.token;
        options.retroarch.cheevos_custom_host = args.retroAchievements.host;
    }
    for (const [name, bytes] of Object.entries(args.configuration.render({ ini: { quote: "all", spaces: true } }))) {
        args.filesystem.mount(`/User/${name}`, bytes, { mode: "rw" });
    }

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
            "-L", args.filesystem.path(`/RetroArch/cores/${core}_libretro.${coreSuffix}`),
            "--verbose",
            "--log-file", args.filesystem.path(`/User/logs/${core}.log`),
            "-f",
            gamePath,
        ],
        isolate: true,
        hooks: { graphics: ["vulkan"], input: [isLinux ? "sdl3" : "xinput"] },
        surfaces: [
            { index: 0, pattern: "RetroArch" },
        ],
    };
};

export default { onPluginLoad, onUpdateContents, onConfigure, onLaunch };
