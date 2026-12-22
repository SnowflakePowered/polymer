import { caches, config } from "polymer:plugin";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { graphicsApis, osIdentifier } from "polymer:sys";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@0.1.1";
import { qtDialogs } from "jsr:@polymer-fe/qt-dialogs@^0.2.0";
import type { Actions, ConfigurationResult, EmulatorLaunchArgs, Package, PauseResumeContext, Storage, GraphicsHook, UserConfiguration } from "polymer:api";
import { Channel } from "polymer:channel";
import { HotkeyParser } from "pkg:hotkeys.ts";
import { android } from "pkg:hooks/android.ts";
import { actions as actionHooks } from "pkg:hooks/actions.ts";

const isAndroid = osIdentifier.startsWith("android-");
/** The document provider through which Polymer serves a guest's VFS paths on Android. */
const DOCUMENTS = "content://gg.polymer.documents";
/** Folders Azahar keeps in its user directory beside the console's nand/ and sdmc/, which stay out of the NAND storage. */
const USER_FOLDERS = ["cache", "cheats", "config", "dump", "gpu_drivers", "load", "log", "screenshots", "shaders", "states", "sysdata", "tmp"];

let script: Channel | null = null;

/** Runs one of the plugin's actions: through the hook script where there is one, otherwise through its hotkey. */
async function activate(actions: Actions, name: string, paused?: boolean): Promise<void> {
    if (script && (await script.request(new TextEncoder().encode(JSON.stringify({ action: name, paused }))))[0] !== 0) return;
    actions[name]?.activate();
}

const runtime = new EmulatorUpdates({
    name: "Azahar",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "stable"),
    connect,
    download,
    unarchive,
    Job,
});

export const onPluginLoad = () => runtime.ready();

export const { onCheckUpdates, onFetchUpdate } = runtime.callbacks("azahar");

export const onConfigure = (_pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
    schema: "azahar/v1",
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
            choices: Array.from({ length: MAX_RESOLUTION }, (_, index) => ({ key: String(index + 1), label: `${400 * (index + 1)}×${240 * (index + 1)}` })),
        }, VSYNC_OPTION, FRAME_LIMIT_OPTION],
    }, {
        key: "cpu",
        title: "CPU",
        options: [CPU_CLOCK_OPTION],
    }],
    values: {
        graphics: {
            api: graphicsApi(userConfiguration)?.hook ?? null,
            resolution: internalResolution(userConfiguration),
            vsync: userConfiguration?.graphics?.vsync !== false,
            frameLimit: frameLimit(userConfiguration),
        },
        cpu: { clock: cpuClock(userConfiguration) },
    },
});

const VSYNC_OPTION = {
    key: "vsync",
    title: "VSync",
    description: "Synchronize frames to the display's refresh rate to prevent tearing.",
    type: "bool",
    default: true,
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
    { hook: "vulkan", label: "Vulkan", value: 2 },
    { hook: "opengl", label: "OpenGL", value: 1 },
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

export const onLaunch = async (args: EmulatorLaunchArgs<
    { storage: { use_custom_storage: boolean, nand_directory: string, sdmc_directory: string }, layout: { layout_option: number, secondary_display_layout: number }, preferences: { user_directory: string }, renderer: { resolution_factor: number, graphics_api: number, use_vsync: boolean, frame_limit: number }, core: { cpu_clock_percentage: number } },
    Readonly<{ ctrnand?: Storage }>
>) => {
    if (!args.storage.ctrnand) {
        throw new Error("Select a Nintendo 3DS NAND and save repository before launching Azahar.");
    }
    const fs = args.filesystem;
    script = null;
    const options = args.configuration.options();
    options.renderer.resolution_factor = internalResolution(args.userConfiguration);
    options.renderer.graphics_api = graphicsApi(args.userConfiguration).value;
    options.renderer.use_vsync = args.userConfiguration?.graphics?.vsync !== false;
    options.renderer.frame_limit = frameLimit(args.userConfiguration);
    options.core.cpu_clock_percentage = cpuClock(args.userConfiguration);
    if (isAndroid) {
        options.storage.use_custom_storage = false;
        options.layout.layout_option = 1;
        options.layout.secondary_display_layout = 2;
        if (!installed) throw new Error("Install Azahar from Google Play, then launch again.");
        fs.mount("/Azahar.apk", installed.apk, { mode: "rx" });
        fs.mount("/android");
        fs.mount("/android/data", caches.android, { mode: "rwx" });
        fs.mount("/Storage", args.storage.ctrnand, { mode: "rwx" });
        fs.mount("/Storage/nand/dbs/certs.db");
        for (const folder of USER_FOLDERS) fs.mount(`/Storage/${folder}`);
        fs.mount("/Storage/.nomedia", new Uint8Array(), { mode: "rw" });
        const tree = `${DOCUMENTS}/tree/${encodeURIComponent(fs.path("/Storage"))}`;
        options.preferences.user_directory = tree;
        const rendered = args.configuration.render({ ini: { quote: "strings", escape: true } });
        fs.mount("/Storage/config/config.ini", rendered["qt-config.ini"], { mode: "rw" });
        fs.mount(`/android/data/shared_prefs`);
        fs.mount(`/android/data/shared_prefs/${installed.name}_preferences.xml`, rendered["preferences.xml"], { mode: "rw" });
        const game = fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });
        const channel = script = new Channel();
        return {
            command: fs.path("/Azahar.apk"),
            intent: {
                activity: "org.citra.citra_emu.activities.EmulationActivity",
                action: "android.intent.action.VIEW",
                data: `${DOCUMENTS}/document/${encodeURIComponent(game)}`,
                extras: {
                    "gg.polymer.guest.GRANTS": [tree],
                },
            },
            hooks: { graphics: [graphicsApi(args.userConfiguration).hook], input: [], scripts: [{ script: android, channel }] },
            surfaces: [{ index: 0 }, { index: 1 }],
        };
    }
    fs.mount("/Azahar", await runtime.launch(), { mode: "rx" });
    fs.mount("/Azahar/user");
    // Polymer's 3DS volume contains both nand/ and sdmc/, including title tickets.
    fs.mount("/Storage", args.storage.ctrnand, { mode: "rwx" });
    fs.mount("/Storage/nand/dbs/certs.db");
    fs.mount("/User");
    const game = fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });
    options.storage.nand_directory = fs.path("/Storage/nand");
    options.storage.sdmc_directory = fs.path("/Storage/sdmc");
    for (const [name, bytes] of Object.entries(args.configuration.render({ ini: { quote: "strings", escape: true } }))) {
        fs.mount(`/Azahar/user/config/${name}`, bytes, { mode: "rw" });
    }
    script = new Channel();
    return {
        command: fs.path("/Azahar/azahar.exe"),
        workingDirectory: fs.path("/Azahar"),
        argv: [game],
        env: [["USERPROFILE", fs.path("/User")], ["APPDATA", fs.path("/User/AppData/Roaming")],
            ["LOCALAPPDATA", fs.path("/User/AppData/Local")], ["TEMP", fs.path("/User/Temp")],
            ["TMP", fs.path("/User/Temp")]],
        isolate: true,
        hooks: { graphics: [graphicsApi(args.userConfiguration).hook], input: ["sdl2"], scripts: [qtDialogs, { script: actionHooks, channel: script }] },
        surfaces: [{ index: 0, pattern: "^Azahar [^|]*\\| [^|]*$" }, { index: 1, pattern: "\\| Secondary Window$" }],
    };
};

export const onParseHotkey = (expression: string) => HotkeyParser.parse(expression);

export const onPauseResume = (context: PauseResumeContext) => activate(context.actions, "pause", context.pauseState === "pause");

export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch, onParseHotkey, onPauseResume };
