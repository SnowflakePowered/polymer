import { Cores, type CoreUpdate } from "pkg:cores.ts";
import type { ContentUpdate, UpdateQuery, PluginCacheDirectory } from "polymer:api";
import { runtimeUpdates } from "polymer:updates";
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

const contents = runtimeUpdates(runtime, "retroarch");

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
    else yield* contents.onCheckUpdates(query);
}

export async function onFetchUpdate(candidate: CoreUpdate | ContentUpdate<Awaited<ReturnType<typeof runtime.release>>>,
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
    const core = requested && requested !== "default" ? cores.find(item => item.id === requested) : cores[0];
    if (!core) throw new Error("Install a compatible core in RetroArch resources.");
    const options = args.configuration.options();
    args.filesystem.mount("/RetroArch", await runtime.launch(), { mode: "rx" });
    args.filesystem.mount("/User/saves");
    args.filesystem.mount("/User/states");
    args.filesystem.mount("/User/logs");
    args.filesystem.mount("/User/system");
    const gamePath = args.filesystem.mount("/Game", args.launchSet[0].package, { mode: "rx" });

    args.filesystem.mount("/Core", core.directory, { mode: "rx" });
    if (core.id === "pcsx2") await mountPs2Bios(args, options);
    if (args.console === "NINTENDO_N64") swapZTrigger(args, options);

    options.retroarch.core_options_path = args.filesystem.path("/User/core-options.cfg");
    options.retroarch.system_directory = args.filesystem.path("/User/system");
    options.retroarch.savefile_directory = args.filesystem.path("/User/saves");
    options.retroarch.savestate_directory = args.filesystem.path("/User/states");
    options.retroarch.log_dir = args.filesystem.path("/User/logs");
    options.retroarch.libretro_directory = args.filesystem.path("/Core");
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
            "-L", args.filesystem.path(`/Core/${core.file}`),
            "--verbose",
            "--log-file", args.filesystem.path(`/User/logs/${core.id}.log`),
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

export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onImportResource, onListResources, onListPlatforms, onConfigure, onLaunch };
