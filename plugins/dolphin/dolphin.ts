import { graphicsApis, osIdentifier } from "polymer:sys";
import { caches, config, installed } from "polymer:plugin";
import { credentials } from "polymer:credentials";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@0.1.2";
import { qtDialogs } from "jsr:@polymer-fe/qt-dialogs@^0.2.0";
import { controllers } from "pkg:hooks/controllers.ts";
import { android } from "pkg:hooks/android/android.ts";
import androidInput from "pkg:hooks/android/input.toml";
import { actions as actionHooks } from "pkg:hooks/actions.ts";
import dolphinCodec from "pkg:codecs/dolphin.ts";
import { Channel } from "polymer:channel";
const isMacos = osIdentifier.startsWith("macos-");
const isLinux = osIdentifier.startsWith("linux-");
const isAndroid = osIdentifier.startsWith("android-");
const runtime = new EmulatorUpdates({
    name: "Dolphin",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "stable"),
    connect,
    download,
    unarchive,
    Job,
});
import type {
    Actions,
    ControllerChangeContext as HostControllerChangeContext,
    ControllerMapping,
    ControllerTopology,
    ConfigurationResult,
    EmulatorLaunchArgs,
    Package,
    DirectoryResource,
    FileEntry,
    QuitContext,
    Storage,
    PauseResumeContext,
    StateContext,
    UserConfiguration,
    GraphicsHook,
} from "polymer:api";
import { HotkeyParser } from "pkg:hotkeys.ts";

type Options = {
        achievements: {
            enabled: boolean,
            hardcore_enabled: boolean,
            username: string,
            api_token: string,
            host_url: string,
        },
        main: {
            analytics: {
                enabled: boolean,
                permission_asked: boolean,
            },
            core: {
                overclock_enable: boolean,
                overclock: number,
                emulation_speed: number,
                gfx_backend: string,
                gci_folder_a_path: string,
                enable_cheats: boolean,
                default_iso: string,
                wii_sd_card: boolean,
                wii_sd_card_allow_writes: boolean,
                wii_sd_card_enable_folder_sync: boolean,
                wii_sd_card_filesize: number,
                enable_save_states: boolean,
                slot_a: string,
                slot_b: string,
                wiimote_continuous_scanning: boolean,
                wiimote_controller_interface: boolean,
                auto_disc_change: boolean,
            },
            general: {
                nand_root_path: string,
                wii_sd_card_path: string,
                hotkeys_require_focus: boolean,
            },
            display: {
                render_to_main: boolean,
                render_window_auto_size: boolean,
            },
            input: {
                background_input: boolean,
            },
            interface: {
                confirm_stop: boolean,
                skip_n_kit_warning: boolean,
                use_panic_handlers: boolean,
            },
        },
        gfx: {
            settings: {
                hires_textures: boolean,
                enable_mods: boolean,
                aspect_ratio: string,
                internal_resolution: number,
                shader_compilation_mode: string,
            },
            hardware: {
                vsync: boolean,
            },
        },
        ports: {
            NINTENDO_WII: {
                wii: Record<string, {
                    relative_input: boolean,
                    source: number,
                }>,
            },
        },
};

const DISC_IMAGE_EXTENSIONS = [".iso", ".rvz", ".wbfs", ".gcz"];

function isDiscImage(path: string): boolean {
    const lowerPath = path.toLowerCase();
    return DISC_IMAGE_EXTENSIONS.some(extension => lowerPath.endsWith(extension));
}

function isNKit(path: string): boolean {
    return /\.nkit\.(?:iso|gcz)$/i.test(path);
}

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

export const onConfigure = (
    _pkg: Package,
    userConfiguration?: UserConfiguration,
): ConfigurationResult => ({
    schema: "dolphin/v1",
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
            choices: Array.from({ length: MAX_RESOLUTION }, (_, index) => ({ key: String(index + 1), label: `${640 * (index + 1)}×${528 * (index + 1)}` })),
        }, SHADER_COMPILATION_OPTION, VSYNC_OPTION, FRAME_LIMIT_OPTION],
    }, {
        key: "cpu",
        title: "CPU",
        options: [CPU_CLOCK_OPTION],
    }, ACHIEVEMENTS_GROUP],
    values: {
        graphics: {
            api: graphicsApi(userConfiguration)?.hook ?? null,
            resolution: internalResolution(userConfiguration),
            shaders: shaderCompilation(userConfiguration),
            vsync: userConfiguration?.graphics?.vsync === true,
            frameLimit: frameLimit(userConfiguration),
        },
        cpu: { clock: cpuClock(userConfiguration) },
        achievements: { retroachievements: userConfiguration?.achievements?.retroachievements === true },
    },
});

const GRAPHICS_APIS = ([
    { hook: "d3d11", label: "Direct3D 11", value: "D3D" },
    { hook: "d3d12", label: "Direct3D 12", value: "D3D12" },
    { hook: "metal", label: "Metal", value: "Metal" },
    { hook: "vulkan", label: "Vulkan", value: "Vulkan" },
    { hook: "opengl", label: "OpenGL", value: "OGL" },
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

const SHADER_COMPILATION_MODES = [
    { key: "Synchronous", label: "Specialized" },
    { key: "SynchronousUberShaders", label: "Exclusive Ubershaders" },
    { key: "AsynchronousUberShaders", label: "Hybrid Ubershaders" },
    { key: "AsynchronousSkipRendering", label: "Skip Drawing" },
];

const SHADER_COMPILATION_OPTION = {
    key: "shaders",
    title: "Ubershaders",
    description: "Ubershaders reduce stutter while new shaders compile, at a performance cost.",
    type: "select",
    default: "Synchronous",
    choices: SHADER_COMPILATION_MODES,
} as const;

function shaderCompilation(configuration?: UserConfiguration): string {
    const value = configuration?.graphics?.shaders;
    return SHADER_COMPILATION_MODES.find(mode => mode.key === value)?.key ?? "Synchronous";
}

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

const MAX_RESOLUTION = 8;

function internalResolution(configuration?: UserConfiguration): number {
    const value = configuration?.graphics?.resolution;
    return typeof value === "number" && Number.isInteger(value) ? Math.min(MAX_RESOLUTION, Math.max(1, value)) : 1;
}

const WII_REMOTE_SLOT_COUNT = 4;
const WII_REMOTE_SOURCE_NAMES = ["None", "Emulated Wii Remote", "Real Wii Remote"] as const;
let loadedWiimoteMappings: Array<ControllerMapping | undefined> | null = null;
// Windows applies controller changes inside Dolphin through the controllers hook script.
let controllerChannel: Channel | null = null;
const CONTROLLER_SCRIPT_TIMEOUT_MS = 10_000;
// Windows and Android run Dolphin's actions through a hook script; Android also runs quick resume through it.
let script: Channel | null = null;
const RESUME_TIMEOUT_MS = 120_000;
/** The save-state directory as Dolphin's Android build sees it, which its hook script saves to by path. */
let cardBoot = false;
let stateSaves: string | null = null;

/** Runs one of the plugin's actions: through the hook script where there is one, otherwise through its hotkey. */
async function activate(actions: Actions, name: string, paused?: boolean): Promise<void> {
    if (script && (await script.request(new TextEncoder().encode(JSON.stringify({ action: name, paused }))))[0] !== 0) return;
    const action = actions[name];
    if (!action) throw new Error(`Dolphin action '${name}' is unavailable`);
    action.activate();
}

/** Loads `state` once Dolphin is running, since its Android activity takes only the games to boot. */
async function resume(channel: Channel, state: string): Promise<void> {
    const request = new TextEncoder().encode(JSON.stringify({ resume: state }));
    const deadline = Date.now() + RESUME_TIMEOUT_MS;
    while (Date.now() < deadline) {
        if ((await channel.request(request))[0] === 1) return;
        await new Promise(resolve => setTimeout(resolve, 250));
    }
    throw new Error("Dolphin did not start emulating");
}

function usesRealWiimote(mapping: ControllerMapping): boolean {
    if (!mapping.connected || mapping.target.group !== "wii") return false;
    const device = mapping.device;
    if (!device?.capabilities.includes("rawHid")) return false;
    return (device.vendorId === 0x057e
        && (device.productId === 0x0306 || device.productId === 0x0330))
        || device.profile?.startsWith("nintendo.wiimote.") === true
        || device.name.startsWith("Nintendo RVL-CNT");
}

function wiimoteSource(mapping: ControllerMapping): 0 | 1 | 2 {
    return usesRealWiimote(mapping) ? 2 : mapping.connected ? 1 : 0;
}

function usesRelativeInput(mapping: ControllerMapping): boolean {
    // This configures the persistent emulated mapping for the slot. Keep it
    // while the source is None so reconnecting a gamepad cannot reset it.
    return mapping.pointer.mode === "relative";
}

function requiresWiimoteMappingReload(
    loaded: ControllerMapping | undefined,
    current: ControllerMapping,
): boolean {
    if (!loaded) return true;
    // Dolphin only sees the stable Polymer virtual gamepad, its emulated
    // layout, and IR mode. Physical projection and custom bindings are applied
    // by the host before events reach that virtual device.
    return loaded.gamepad !== current.gamepad
        || loaded.layout !== current.layout
        || usesRelativeInput(loaded) !== usesRelativeInput(current);
}

function wiimoteMappings(topology: ControllerTopology): Array<ControllerMapping | undefined> {
    const slots = Array<ControllerMapping | undefined>(WII_REMOTE_SLOT_COUNT).fill(undefined);
    for (const mapping of topology.mappings.filter(mapping => mapping.target.group === "wii")) {
        const port = mapping.target.port;
        if (!Number.isInteger(port) || port < 0 || port >= WII_REMOTE_SLOT_COUNT) {
            throw new RangeError(`invalid Wii Remote port ${port}`);
        }
        if (slots[port]) throw new TypeError(`Wii Remote port ${port} is mapped more than once`);
        slots[port] = mapping;
    }
    return slots;
}

function wiimoteDiagnostics(topology: ControllerTopology) {
    return wiimoteMappings(topology).map((mapping, port) => mapping
        ? {
            port,
            gamepad: mapping.gamepad,
            connected: mapping.connected,
            requestedSource: WII_REMOTE_SOURCE_NAMES[wiimoteSource(mapping)],
            relativeInput: usesRelativeInput(mapping),
            pointer: mapping.pointer,
            source: mapping.source ?? null,
            device: mapping.device
                ? {
                    id: mapping.device.id,
                    name: mapping.device.name,
                    profile: mapping.device.profile,
                    vendorId: mapping.device.vendorId,
                    productId: mapping.device.productId,
                    role: mapping.device.role,
                    capabilities: mapping.device.capabilities,
                }
                : null,
        }
        : {
            port,
            gamepad: null,
            connected: false,
            requestedSource: "None",
            relativeInput: false,
            pointer: null,
            source: null,
            device: null,
        });
}

function pointerTopology(topology: ControllerTopology): ControllerTopology {
    return {
        mappings: topology.mappings.map(mapping => ({
            ...mapping,
            pointer: {
                ...mapping.pointer,
                source: isAndroid ? "hostMouse" : mapping.pointer.source,
                mode: mapping.target.group !== "wii"
                    ? "none"
                    : isAndroid || mapping.source?.kind === "keyboardMouse" || mapping.pointer.source === "hostMouse"
                        ? "absoluteScreen"
                        : mapping.device?.capabilities.includes("pointerAngular")
                            ? "absoluteDevice"
                            : "relative",
            },
        })),
    };
}

async function applyWiiConnectionChanges(
    context: ControllerChangeContext,
    topology: ControllerTopology,
): Promise<void> {
    const started = Date.now();
    const mappings = wiimoteMappings(topology);
    const previousMappings = wiimoteMappings(pointerTopology(context.previousTopology));
    if (mappings.every(mapping => mapping === undefined)) return;
    loadedWiimoteMappings ??= [...previousMappings];
    const current = mappings
        .map(mapping => mapping ? wiimoteSource(mapping) : 0);
    const previousSources = previousMappings
        .map(mapping => mapping ? wiimoteSource(mapping) : 0);
    const mappingReloadPorts = new Set(mappings.flatMap((mapping, port) =>
        mapping
            && current[port] === 1
            && requiresWiimoteMappingReload(loadedWiimoteMappings?.[port], mapping)
            ? [port]
            : [],
    ));
    console.info(`polymer dolphin: controller topology previous=${JSON.stringify(wiimoteDiagnostics(context.previousTopology))} requested=${JSON.stringify(wiimoteDiagnostics(topology))}`);
    if (current.every((source, port) => source === previousSources[port])
        && mappingReloadPorts.size === 0) {
        console.info("polymer dolphin: controller configuration skipped; live sources and mappings are unchanged");
        return;
    }
    if (!controllerChannel) throw new Error("Dolphin's controllers hook script is not attached");
    const reload = [...mappingReloadPorts][0] ?? 255;
    const relative = mappings[reload] && usesRelativeInput(mappings[reload]) ? 1 : 0;
    const reply = await Promise.race([
        controllerChannel.request(new Uint8Array([...current, reload, relative])),
        new Promise<never>((_, reject) => setTimeout(
            () => reject(new Error("Dolphin's controllers hook script did not answer")),
            CONTROLLER_SCRIPT_TIMEOUT_MS,
        )),
    ]);
    const applied = Array.from(reply);
    if (applied.length !== WII_REMOTE_SLOT_COUNT || applied.some((source, port) => source !== current[port])) {
        throw new Error(`Dolphin shows Wii Remote sources ${JSON.stringify(applied)}, expected ${JSON.stringify(current)}`);
    }
    for (const port of mappingReloadPorts) loadedWiimoteMappings[port] = mappings[port];
    console.info(`polymer dolphin: hook script applied Wii sources=${JSON.stringify(applied)} reload=${reload} relative=${relative} elapsed_ms=${Date.now() - started}`);
}

export const onPluginLoad = () => runtime.ready();

const updates = runtime.callbacks("dolphin");

export const onCheckUpdates: typeof updates.onCheckUpdates = async function* (query) {
    if (!installed) yield* updates.onCheckUpdates(query);
};

export const onFetchUpdate = updates.onFetchUpdate;

export const onLaunch = async (args: EmulatorLaunchArgs<Options, Readonly<{ nand?: Storage, slotA?: Storage, slotB?: Storage, sd?: Storage }>>) => {
    const gameName = args.launchSet[0].package.filename;
    const isWii = args.console === "NINTENDO_WII";
    const controllerTopology = pointerTopology(args.controllerTopology);
    // Wii WADs are installed into the selected NAND before onLaunch and
    // must continue to boot by title ID. Disc images instead need to remain
    // visible as files and be passed to Dolphin with -e.
    const launchesNandTitle = isWii && !isDiscImage(gameName);

    let dolphin: DirectoryResource | FileEntry = installed?.apk ?? await runtime.launch();
    if (dolphin.kind === "directory") {
        for await (const entry of dolphin) {
            if (isMacos && entry.kind === "directory" && entry.name === "Dolphin.app") dolphin = entry;
            if (isLinux && entry.kind === "file" && /\.appimage$/i.test(entry.name)) dolphin = entry;
            if (isAndroid && entry.kind === "file" && /\.apk$/i.test(entry.name)) dolphin = entry;
        }
    }
    const guest = installed?.name ?? "org.dolphinemu.dolphinemu";
    const user = isAndroid ? `/android/external/files/guests/${guest}` : "/User";
    args.filesystem.mount(isMacos ? "/Dolphin.app" : isAndroid ? "/Dolphin.apk" : "/Dolphin", dolphin, { mode: "rx" });
    if (isAndroid) {
        args.filesystem.mount("/android");
        args.filesystem.mount("/android/data", caches.android, { mode: "rwx" });
        args.filesystem.mount("/android/external", caches["android-external"], { mode: "rwx" });
    }
    args.filesystem.mount(`${user}/StateSaves`, args.saveStates.directory, { mode: "rwx" });
    stateSaves = isAndroid ? args.filesystem.path(`${user}/StateSaves`) : null;
    args.filesystem.mount(`${user}/Logs/dolphin.log`, new Uint8Array(), { mode: "rw" });
    if (args.storage.slotA) {
        args.filesystem.mount("/MemoryCard/USA", args.storage.slotA, {
            mode: "rwx",
            format: dolphinCodec,
        });
    }
    if (isWii) {
        if (!args.storage.nand) {
            throw new TypeError("a Wii launch requires installed NAND storage");
        }
        args.filesystem.mount(`${user}/Wii`, args.storage.nand, { mode: "rwx" });
    }
    const discPaths = launchesNandTitle ? [] : args.launchSet.length > 1
        ? args.launchSet.map((disc, index) => args.filesystem.mount(`/Game/Disc${index}`, disc.package, { mode: "rx" }))
        : [args.filesystem.mount("/Game", args.launchSet[0].package, { mode: "rx" })];
    let gamePath = discPaths.length > 1
        ? args.filesystem.mount("/Game/discs.m3u", new TextEncoder().encode(discPaths
            .map((_, offset) => discPaths[(args.initialDiscIndex + offset) % discPaths.length])
            .join("\n")), { mode: "r" })
        : discPaths[0] ?? null;

    const options = args.configuration.options().main;
    // Resolve Dolphin's first-run telemetry choice in generated Dolphin.ini.
    // Telemetry remains disabled and Dolphin does not open its consent dialog.
    options.analytics.enabled = false;
    options.analytics.permission_asked = true;
    options.core.gfx_backend = graphicsApi(args.userConfiguration).value;
    options.core.overclock_enable = cpuClock(args.userConfiguration) !== 100;
    options.core.overclock = cpuClock(args.userConfiguration) / 100;
    for (const mod of args.mods) if (mod.format === "dolphin.textures") {
        args.filesystem.mount(user + "/Load/Textures/" + mod.title, mod.root, { mode: "rx" });
        args.configuration.options().gfx.settings.hires_textures = true;
    }
    const graphics = [];
    const patches = [];
    for (const [index, mod] of args.mods.entries()) {
        if (mod.format === "dolphin.dit") {
            args.filesystem.mount(user + "/Load/DynamicInputTextures/" + mod.title, mod.root, { mode: "rx" });
        }
        if (mod.format === "dolphin.graphicmods") {
            const path = mod.title + "/" + index;
            args.filesystem.mount(user + "/Load/GraphicMods/" + path, mod.root, { mode: "rx" });
            graphics.push({ source: "user", path: path + "/metadata.json", weight: index, enabled: true });
            args.configuration.options().gfx.settings.enable_mods = true;
        }
        if (mod.format === "wii.riivolution") {
            if (!gamePath || discPaths.length !== 1) throw new Error("Riivolution requires one disc");
            const path = "/Riivolution/" + index;
            const root = args.filesystem.mount(path, mod.root, { mode: "rx" });
            const start = patches.length;
            if (mod.root.kind !== "directory") throw new Error("Riivolution requires a directory");
            for await (const dir of mod.root) {
                if (dir.name !== "riivolution" || dir.kind !== "directory") continue;
                for await (const file of dir) {
                    if (file.kind !== "file" || !file.name.endsWith(".xml")) continue;
                    patches.push({ root, xml: args.filesystem.path(path + "/riivolution/" + file.name), options: Array.isArray(mod.options?.choices) ? mod.options.choices.filter(choice => !choice.xml || choice.xml === file.name) : [] });
                }
            }
            if (patches.length === start) throw new Error("No compatible Riivolution definition");
        }
    }
    if (graphics.length) {
        const id = args.mods.find(m => m.format === "dolphin.graphicmods")!.title;
        args.filesystem.mount(user + "/Config/GraphicMods/" + id + ".json", new TextEncoder().encode(JSON.stringify({ mods: graphics })), { mode: "r" });
    }
    if (patches.length) {
        const descriptor = { type: "dolphin-game-mod-descriptor", version: 1, "base-file": gamePath, riivolution: { patches } };
        gamePath = args.filesystem.mount("/Game/Polymer.json", new TextEncoder().encode(JSON.stringify(descriptor)), { mode: "r" });
    }
    args.configuration.options().gfx.settings.aspect_ratio = "Stretch";
    args.configuration.options().gfx.settings.internal_resolution = internalResolution(args.userConfiguration);
    args.configuration.options().gfx.settings.shader_compilation_mode = shaderCompilation(args.userConfiguration);
    args.configuration.options().gfx.hardware.vsync = args.userConfiguration?.graphics?.vsync === true;
    options.core.emulation_speed = frameLimit(args.userConfiguration) / 100;
    options.core.gci_folder_a_path = args.filesystem.path("/MemoryCard/USA");
    // Dolphin disables save states by default in current development builds.
    // Polymer uses them for both explicit state slots and quick resume.
    const card = args.mods.find(mod => mod.format === "wii.sd");
    cardBoot = !!card?.entrypoint;
    if (args.storage.sd) {
        options.general.wii_sd_card_path = args.filesystem.mount(user + "/SD/sd.raw", args.storage.sd, { mode: "rw" });
        options.core.wii_sd_card = true;
        options.core.wii_sd_card_allow_writes = true;
        options.core.wii_sd_card_enable_folder_sync = false;
        if (card?.capacity) options.core.wii_sd_card_filesize = card.capacity;
    }
    if (card?.entrypoint) {
        if (!args.storage.sd || !gamePath || patches.length || discPaths.length !== 1) throw new Error("SD launcher requires a single unmodified disc");
        options.core.default_iso = gamePath;
        args.filesystem.mount("/Card", card.root, { mode: "rx" });
        gamePath = args.filesystem.path("/Card/" + card.entrypoint);
    }
    options.core.enable_save_states = !cardBoot;
    options.core.slot_a = "MemoryCardFolder";
    options.core.slot_b = "None";
    options.core.auto_disc_change = discPaths.length > 1;

    options.general.hotkeys_require_focus = false;
    // Keep Dolphin's control window available for live settings automation;
    // the D3D render surface remains a separate tracked window.
    options.display.render_to_main = false;
    // The fixed swapchain owns the render size; XFB-driven Qt resizes can
    // otherwise replace the client dimensions after Polymer sets them.
    options.display.render_window_auto_size = false;
    if (isWii) {
        options.general.nand_root_path = args.filesystem.path(`${user}/Wii`);
    }
    // Polymer owns the focused host window while Dolphin renders through an
    // isolated capture surface. Dolphin must continue polling the injected
    // virtual controller while its own hidden window is not foreground.
    options.input.background_input = true;
    // NKit images trigger a modal warning before emulation starts. Polymer
    // launches Dolphin unattended, so the warning must never block startup.
    options.interface.confirm_stop = false;
    options.interface.skip_n_kit_warning = true;
    options.interface.use_panic_handlers = false;

    const achievements = args.configuration.options().achievements;
    const account = args.retroAchievements && await credentials.get("retroachievements");
    achievements.enabled = Boolean(account);
    if (args.retroAchievements && account) {
        achievements.username = account.username;
        achievements.api_token = account.secrets.token;
        achievements.hardcore_enabled = args.retroAchievements.hardcore;
        achievements.host_url = args.retroAchievements.host;
    }

    if (isWii) {
        console.info(`polymer dolphin: launch Wii assignments=${JSON.stringify(wiimoteDiagnostics(controllerTopology))}`);
        // The synthetic HID topology can arrive just after Dolphin's first
        // scanner pass and can change while a mixed-controller session is live.
        // Keep the Real Wiimote scanner active, but do not expose its devices
        // through ControllerInterface where the SDL/emulated path could claim it.
        options.core.wiimote_continuous_scanning = true;
        options.core.wiimote_controller_interface = false;
        const wiiOptions = args.configuration.options().ports.NINTENDO_WII.wii;
        for (const [port, mapping] of wiimoteMappings(controllerTopology).entries()) {
            const slot = wiiOptions[port];
            if (!slot) throw new TypeError(`configuration omits Wii Remote port ${port}`);
            slot.relative_input = mapping ? usesRelativeInput(mapping) : false;
            slot.source = mapping ? wiimoteSource(mapping) : 0;
        }
    }

    // Batch mode never shows Dolphin's control window. Polymer already
    // isolates that UI on a private desktop and owns process termination.
    const quickResume = !cardBoot && !isNKit(args.launchSet[0].package.filename)
        ? args.saveStates.quickResume
        : null;
    const argv = ["-u", args.filesystem.path(user)];
    if (launchesNandTitle) {
        const titleId = args.launchSet[0].package.titleId?.replace(/^0x/i, "").toLowerCase();
        if (!titleId || !/^[0-9a-f]{16}$/.test(titleId)) {
            throw new TypeError("a Wii launch requires a 16-character installed title ID");
        }
        argv.push("--nand_title", titleId);
    } else {
        argv.push("-e", gamePath!);
    }
    if (quickResume) {
        args.filesystem.mount("/QuickResume/state.sav", quickResume.state, { mode: "r" });
        argv.push("--save_state", args.filesystem.path("/QuickResume/state.sav"));
    }
    controllerChannel = isAndroid ? null : new Channel();
    script = isMacos || isLinux ? null : new Channel();
    const configuration = isMacos ? {
        ...args.configuration,
        render() {
            const files = { ...args.configuration.render() };
            const path = "Config/Hotkeys.ini";
            // Quartz polls native key state; its F13/F14 names are numeric.
            const hotkeys = new TextDecoder().decode(files[path])
                .replace("DInput/0/Keyboard Mouse", "Quartz/0/Keyboard & Mouse")
                .replace(/\bCtrl\b/g, "`Left Control`")
                .replace(/\bShift\b/g, "`Left Shift`")
                .replace(/\bAlt\b/g, "`Left Alt`")
                .replace(/\bESCAPE\b/g, "Escape")
                .replace(/\bRETURN\b/g, "Return")
                .replace(/\bTAB\b/g, "Tab")
                .replace(/\bF13\b/g, "`Key 105`")
                .replace(/\bF14\b/g, "`Key 107`");
            files[path] = new TextEncoder().encode(hotkeys);
            return files;
        },
    } : args.configuration;
    args.filesystem.mount(user, configuration, { mode: "rw" });

    if (isAndroid) {
        if (launchesNandTitle) throw new TypeError("Dolphin on Android boots discs and executables, not installed NAND titles");
        const channel = script = new Channel();
        if (quickResume) {
            resume(channel, args.filesystem.path("/QuickResume/state.sav"))
                .catch(error => console.error(`polymer dolphin: quick resume failed: ${error}`));
        }
        return {
            command: args.filesystem.path("/Dolphin.apk"),
            intent: {
                activity: "org.dolphinemu.dolphinemu.activities.EmulationActivity",
                extras: { SelectedGames: [gamePath!] },
            },
            hooks: { graphics: [graphicsApi(args.userConfiguration).hook], input: [], scripts: [{ script: android, input: androidInput, channel }] },
            controllerTopology,
            surfaces: [{ index: 0, resolution: [640, 528], pattern: "Dolphin" }],
            quickResume,
        };
    }

    return {
        command: args.filesystem.path(isMacos ? "/Dolphin.app/Contents/MacOS/Dolphin" : isLinux ? "/Dolphin/usr/bin/dolphin-emu" : "/Dolphin/Dolphin.exe"),
        workingDirectory: args.filesystem.path(isMacos ? "/Dolphin.app/Contents/MacOS" : "/Dolphin"),
        env: isMacos || isLinux ? [] : [
            ["USERPROFILE", args.filesystem.path("/User")],
            ["APPDATA", args.filesystem.path("/User/AppData/Roaming")],
            ["LOCALAPPDATA", args.filesystem.path("/User/AppData/Local")],
            ["TEMP", args.filesystem.path("/User/Temp")],
            ["TMP", args.filesystem.path("/User/Temp")],
        ],
        argv,
        isolate: true,
        hooks: {
            graphics: [graphicsApi(args.userConfiguration).hook],
            input: isMacos ? ["sdl3"] : isLinux ? ["sdl3", "bluez"] : ["sdl3", "bluetooth-api-win32"],
            scripts: [
                qtDialogs,
                { script: controllers, channel: controllerChannel! },
                ...script ? [{ script: actionHooks, channel: script }] : [],
            ],
        },
        controllerTopology,
        surfaces: [
            {
                index: 0,
                resolution: [640, 528],
                pattern: "Dolphin",
            },
        ],
        quickResume,
    }
}

type ControllerChangeContext = HostControllerChangeContext<Options>;

export const onControllerChanged = async (context: ControllerChangeContext) => {
    const started = Date.now();
    const topology = pointerTopology(context.topology);
    const mappings = wiimoteMappings(topology);
    if (mappings.every(mapping => mapping === undefined)) {
        return { controllerTopology: topology };
    }
    const wiiOptions = context.configuration.options().ports.NINTENDO_WII.wii;
    for (const [port, mapping] of mappings.entries()) {
        const slot = wiiOptions[port];
        if (!slot) throw new TypeError(`configuration omits Wii Remote port ${port}`);
        slot.relative_input = mapping ? usesRelativeInput(mapping) : false;
        slot.source = mapping ? wiimoteSource(mapping) : 0;
    }
    context.filesystem.flush();
    console.info("polymer dolphin: published controller configuration before UI automation");
    await applyWiiConnectionChanges(context, topology);
    console.info(`polymer dolphin: onControllerChanged completed in ${Date.now() - started}ms applied=${JSON.stringify(wiimoteDiagnostics(topology))}`);
    return { controllerTopology: topology };
};

export const onParseHotkey = (expression: string) => HotkeyParser.parse(expression);

export const onPauseResume = (context: PauseResumeContext) => activate(context.actions, "pause", context.pauseState === "pause");

const QUICK_RESUME_SLOT = 10;

function nativeSlot(slot: number): number {
    if (!Number.isInteger(slot) || slot < 0 || slot + 1 >= QUICK_RESUME_SLOT) {
        throw new RangeError(`Dolphin save-state slot ${slot} is outside the supported range`);
    }
    return slot + 1;
}

function stateSuffix(slot: number): string {
    return `.s${slot.toString().padStart(2, "0")}`;
}

async function removeNativeState(directory: DirectoryResource, slot: number): Promise<void> {
    for await (const entry of directory) {
        if (entry.kind === "file" && entry.name.toLowerCase().endsWith(stateSuffix(slot))) {
            await directory.remove(entry.name);
        }
    }
}

async function awaitNativeState(directory: DirectoryResource, slot: number): Promise<FileEntry> {
    const suffix = stateSuffix(slot);
    const deadline = Date.now() + 25_000;
    do {
        for await (const entry of directory) {
            // macOS can create AppleDouble metadata alongside the actual state.
            // Dolphin closes its temporary state before renaming it to this suffix.
            if (entry.kind === "file" && !entry.name.startsWith("._") && entry.name.toLowerCase().endsWith(suffix)) {
                return entry;
            }
        }
        await new Promise(resolve => setTimeout(resolve, 50));
    } while (Date.now() < deadline);
    throw new Error(`Dolphin did not create save-state slot ${slot}`);
}

/**
 * Saves or loads the state of `slot`: on Android by its path in the save-state directory, under Dolphin's slot
 * suffix so states Dolphin saved to its slots still load; elsewhere through Dolphin's slot action.
 */
async function stateAction(actions: Actions, directory: DirectoryResource, operation: "load" | "save", slot: number): Promise<void> {
    if (cardBoot) throw new Error("SD launchers do not support save states");
    if (!stateSaves || !script) return activate(actions, `${operation}_state_${slot}`);
    let name = `polymer${stateSuffix(slot)}`;
    if (operation === "load") {
        let found: string | null = null;
        for await (const entry of directory) {
            if (entry.kind === "file" && entry.name.toLowerCase().endsWith(stateSuffix(slot))) found = entry.name;
        }
        if (!found) throw new Error(`Dolphin has no state in slot ${slot}`);
        name = found;
    }
    await script.request(new TextEncoder().encode(JSON.stringify({ [operation]: `${stateSaves}/${name}` })));
}

export const onStateSave = async (context: StateContext) => {
    if (cardBoot) throw new Error("SD launchers do not support save states");
    const slot = nativeSlot(context.slot);
    await removeNativeState(context.directory, slot);
    await stateAction(context.actions, context.directory, "save", slot);
    await awaitNativeState(context.directory, slot);
}

export const onStateResume = (context: StateContext) => stateAction(context.actions, context.directory, "load", nativeSlot(context.slot));

export const onQuit = async (context: QuitContext): Promise<FileEntry | null> => {
    if (cardBoot || isNKit(context.package.filename)) return null;
    await removeNativeState(context.directory, QUICK_RESUME_SLOT);
    await stateAction(context.actions, context.directory, "save", QUICK_RESUME_SLOT);
    return await awaitNativeState(context.directory, QUICK_RESUME_SLOT);
}

export default {
    onPluginLoad,
    onCheckUpdates, onFetchUpdate,
    onConfigure,
    onLaunch,
    onPauseResume,
    onStateSave,
    onStateResume,
    onQuit,
    onControllerChanged,
    onParseHotkey,
}

export async function databaseCodes({ game }: Pick<import("polymer:api").CodeListArgs, "game">) {
    const active = await runtime.active();
    if (!active || !game.serial || !/^[a-z0-9]{6}$/i.test(game.serial)) return {};
    const text = await caches.runtime.open(active.name + "/Sys/GameSettings/" + game.serial + ".ini", { read: true }).text();
    const enabled = new Set<string>();
    let section = "";
    for (const line of text.split(/\r?\n/)) {
        if (line.startsWith("[")) section = line.trim().slice(1, -1);
        if (section.endsWith("_Enabled") && line.startsWith("$")) enabled.add(section.slice(0, -8) + "/" + line.slice(1).trim());
    }
    return { sys: dolphinCodes(text).filter(code => !enabled.has(code.id)).map(code => ({
        ...code, source: "bundled", category: "enhancement", hardcore: "blocked",
    })) };
}

export async function listCodes({ file }: import("polymer:api").CodeListArgs) {
    return dolphinCodes(await file.text());
}

function dolphinCodes(text: string) {
    const entries = [];
    let section = "";
    let current: { id: string; name: string; body: string; section: string } | undefined;
    for (const line of text.split(/\r?\n/)) {
        if (line.startsWith("[")) {
            section = line.trim().slice(1, -1);
            current = undefined;
        } else if (line.startsWith("$") && ["OnFrame", "Gecko", "ActionReplay"].includes(section)) {
            const name = line.slice(1).trim();
            current = { name, id: section + "/" + name, section, body: "" };
            entries.push(current);
        } else if (current && !line.trimStart().startsWith("[")) current.body += line + "\n";
    }
    return entries;
}

export function applyCodes(args: Parameters<typeof onLaunch>[0]) {
    const id = args.launchSet[0].package.serial;
    if (!id || !/^[a-z0-9]{6}$/i.test(id)) throw new Error("Expected a Dolphin game ID");
    const user = isAndroid ? "/android/external/files/guests/" + (installed?.name ?? "org.dolphinemu.dolphinemu") : "/User";
    const lines = [];
    for (const section of ["OnFrame", "Gecko", "ActionReplay"]) {
        const entries = args.codes.filter(code => code.section === section);
        if (!entries.length) continue;
        if (section !== "OnFrame") args.configuration.options().main.core.enable_cheats = true;
        const names = entries.map((code, index) => code.source === "bundled" ? "$" + code.name : "$Polymer " + index);
        lines.push("[" + section + "]", ...entries.flatMap((e, i) => e.source === "bundled" ? [] : [names[i] + "\n" + e.body]), "[" + section + "_Enabled]", ...names);
    }
    args.filesystem.mount(user + "/GameSettings/" + id + ".ini", new TextEncoder().encode(lines.join("\n")), { mode: "r" });
}
