import { graphicsApis, osIdentifier } from "polymer:sys";
import { caches, config } from "polymer:plugin";
import { credentials } from "polymer:credentials";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@^0.1.0";
import { qtDialogs } from "jsr:@polymer-fe/qt-dialogs@^0.1.0";
import { controllers } from "pkg:hooks/controllers.ts";
import { Channel } from "polymer:channel";
const isMacos = osIdentifier.startsWith("macos-");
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
import { uiAutomation, UiAutomationError, type UiLocator, type WindowQuery } from "polymer:uiautomation";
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
    UiNodeSnapshot,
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
                enable_save_states: boolean,
                slot_a: string,
                slot_b: string,
                wiimote_continuous_scanning: boolean,
                wiimote_controller_interface: boolean,
                auto_disc_change: boolean,
            },
            general: {
                nand_root_path: string,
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
            },
        },
        gfx: {
            settings: {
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

function quickResumeEnabled(configuration?: UserConfiguration): boolean {
    return configuration?.quickResume?.enabled !== false;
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
    pkg: Package,
    userConfiguration?: UserConfiguration,
): ConfigurationResult => ({
    schema: "dolphin/v1",
    groups: [{
        key: "quickResume",
        title: "Quick Resume",
        options: [{
            key: "enabled",
            title: "Quick Resume",
            description: "Resume this game where you left off on its next launch.",
            type: "bool",
            default: true,
        }],
    }, {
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
        quickResume: {
            enabled: !isNKit(pkg.filename) && quickResumeEnabled(userConfiguration),
        },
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
// Qt modal exec() can keep AXPress waiting after the dialog is already open.
// Only accept that transport error when the expected window is observable.
async function openDolphinWindow(button: UiLocator, query: WindowQuery) {
    let pressError: unknown;
    try {
        await button.press();
    } catch (error) {
        if (!isMacos || !(error instanceof UiAutomationError)
            || error.kind !== "platform" || !error.message.includes("-25204")) throw error;
        pressError = error;
    }
    try {
        return await uiAutomation.waitForWindow(query);
    } catch (error) {
        throw pressError ?? error;
    }
}

const DOLPHIN_WINDOW_CLOSE_SELECTOR = isMacos ? 'button[name="Close"]' : 'button[name="Close"][stable_id="Close"]';
let loadedWiimoteMappings: Array<ControllerMapping | undefined> | null = null;
// Windows applies controller changes inside Dolphin through the controllers hook script.
let controllerChannel: Channel | null = null;
const CONTROLLER_SCRIPT_TIMEOUT_MS = 10_000;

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

function checkedState(snapshot: UiNodeSnapshot): boolean {
    const checked = snapshot.states.checked;
    if (checked === true || checked === "On") return true;
    if (checked === false || checked === "Off") return false;
    throw new TypeError(`UIA checkbox reported invalid checked state ${JSON.stringify(checked)}`);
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
                mode: mapping.target.group !== "wii"
                    ? "none"
                    : mapping.source?.kind === "keyboardMouse" || mapping.pointer.source === "hostMouse"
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
    const automationStarted = Date.now();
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
        console.info("polymer dolphin: UIA controller configuration skipped; live sources and mappings are unchanged");
        return;
    }
    if (controllerChannel) {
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
        console.info(`polymer dolphin: hook script applied Wii sources=${JSON.stringify(applied)} reload=${reload} relative=${relative} elapsed_ms=${Date.now() - automationStarted}`);
        return;
    }

    // The control window title is Dolphin's source revision. The render window
    // appends pipe-delimited CPU, graphics, audio, and optional game details.
    const dolphin = await uiAutomation.waitForWindow({
        pattern: "^Dolphin [^|]+$",
        selector: 'button[name="Controllers"]',
    });
    const settings = await openDolphinWindow(dolphin.locator('button[name="Controllers"]').nth(1), {
        pattern: "^Settings$",
        selector: 'group[name="Wii Remotes"] combo_box[enabled="true"]',
    });
    const settingsReadyAt = Date.now();
    try {
        const sources = settings.locator(
            'group[name="Wii Remotes"] combo_box[enabled="true"]',
        );
        const before = (await sources.all({ limit: WII_REMOTE_SLOT_COUNT }))
            .map((snapshot, port) => ({
                port,
                name: snapshot.name,
                value: snapshot.value,
                stableId: snapshot.stableId,
            }));
        if (before.length < WII_REMOTE_SLOT_COUNT) {
            throw new RangeError(`Dolphin exposed ${before.length} enabled Wii Remote source controls, expected at least ${WII_REMOTE_SLOT_COUNT}`);
        }
        console.info(`polymer dolphin: UIA Wii sources before=${JSON.stringify(before)} desired=${JSON.stringify(current.map(source => WII_REMOTE_SOURCE_NAMES[source]))}`);
        const sourcesStarted = Date.now();
        const observed = before.map(snapshot => snapshot.value ?? snapshot.name);
        // Arm destination real slots before releasing their old slots. Dolphin
        // moves a released remote through a pool that expires after five
        // seconds; arming first lets HandleWiimoteSourceChange transfer it
        // immediately instead of leaving it in the pool while UIA configures
        // an emulated slot.
        for (let port = 0; port < WII_REMOTE_SLOT_COUNT; port++) {
            if (current[port] === 2 && observed[port] !== "Real Wii Remote") {
                const previousSource = observed[port];
                const sourceStarted = Date.now();
                await sources.nth(port + 1).selectOption("Real Wii Remote");
                observed[port] = "Real Wii Remote";
                console.info(`polymer dolphin: selected Wii Remote ${port + 1} source ${JSON.stringify(previousSource)}->"Real Wii Remote" elapsed_ms=${Date.now() - sourceStarted}`);
            }
        }
        for (const [port, source] of current.entries()) {
            const desired = WII_REMOTE_SOURCE_NAMES[source];
            if (observed[port] !== desired) {
                const previousSource = observed[port];
                const sourceStarted = Date.now();
                await sources.nth(port + 1).selectOption(desired);
                observed[port] = desired;
                console.info(`polymer dolphin: selected Wii Remote ${port + 1} source ${JSON.stringify(previousSource)}->${JSON.stringify(desired)} elapsed_ms=${Date.now() - sourceStarted}`);
            }
        }
        const sourcesAppliedAt = Date.now();

        // Dolphin loads every emulated slot from WiimoteNew.ini at startup, so
        // None -> Emulated only needs the source combo. Reopen a mapping window
        // when the generated mapping itself changed; constructing these Qt
        // dialogs is by far the most expensive part of this callback.
        const configure = settings.locator(
            'group[name="Wii Remotes"] button[name="Configure"]',
        );
        const reloadedPorts: number[] = [];
        for (const [port, source] of current.entries()) {
            if (source !== 1) continue;
            const currentMapping = mappings[port];
            if (!currentMapping) continue;
            if (!mappingReloadPorts.has(port)) continue;
            const mappingStarted = Date.now();
            const mappingQuery = isMacos
                ? { pattern: "^$", selector: 'radio_button[name="Motion Simulation"]' }
                : { pattern: `^Wii Remote ${port + 1}$` };
            const staleWindows = await uiAutomation.windows(mappingQuery);
            for (const stale of staleWindows) {
                await stale.locator(DOLPHIN_WINDOW_CLOSE_SELECTOR).nth(1).press();
            }
            if (staleWindows.length !== 0) {
                const cleanupStarted = Date.now();
                while ((await uiAutomation.windows(mappingQuery)).length !== 0) {
                    if (Date.now() - cleanupStarted >= 2_000) {
                        throw new Error(`Dolphin Wii Remote ${port + 1} configuration did not close`);
                    }
                    await new Promise(resolve => setTimeout(resolve, 25));
                }
            }
            const mapping = await openDolphinWindow(configure.nth(port + 1), mappingQuery);
            try {
                const motionTab = mapping.locator(isMacos ? 'radio_button[name="Motion Simulation"]' : 'tab[name="Motion Simulation"]').nth(1);
                if (isMacos) await motionTab.press();
                else await motionTab.click();
                // Dolphin puts empty QCheckBoxes beside separate QFormLayout
                // labels. Qt UIA consequently names both Cursor bool settings
                // "Point". Cursor defines Relative Input before Auto-Hide, so
                // the first of the two Point checkboxes is deterministic.
                const pointSettings = mapping.locator('check_box[name="Point"]');
                const pointSettingSnapshots = await pointSettings.all({ limit: 3 });
                if (pointSettingSnapshots.length !== 2) {
                    throw new Error(`Dolphin Wii Remote ${port + 1} exposed ${pointSettingSnapshots.length} Point checkboxes, expected Relative Input and Auto-Hide`);
                }
                const relativeInput = pointSettings.nth(1);
                const desired = mappings[port] ? usesRelativeInput(mappings[port]) : false;
                let snapshot = pointSettingSnapshots[0];
                const previousRelativeInput = checkedState(snapshot);
                let observed = previousRelativeInput;
                if (observed !== desired) {
                    await relativeInput.toggle();
                    const toggleStarted = Date.now();
                    do {
                        snapshot = await relativeInput.snapshot();
                        observed = checkedState(snapshot);
                        if (observed === desired) break;
                        await new Promise(resolve => setTimeout(resolve, 25));
                    } while (Date.now() - toggleStarted < 1_000);
                }
                if (observed !== desired) {
                    throw new Error(`Dolphin Wii Remote ${port + 1} Relative Input is ${JSON.stringify(snapshot.states.checked)}, expected ${desired}`);
                }
                reloadedPorts.push(port + 1);
                console.info(`polymer dolphin: reloaded Wii Remote ${port + 1} mappings relativeInput=${JSON.stringify(previousRelativeInput)}->${desired} elapsed_ms=${Date.now() - mappingStarted}`);
            } finally {
                await mapping.locator(DOLPHIN_WINDOW_CLOSE_SELECTOR).nth(1).press();
            }
            loadedWiimoteMappings[port] = currentMapping;
        }
        const mappingWindowsAppliedAt = Date.now();
        const after = (await sources.all({ limit: WII_REMOTE_SLOT_COUNT }))
            .map((snapshot, port) => ({
                port,
                name: snapshot.name,
                value: snapshot.value,
                stableId: snapshot.stableId,
            }));
        if (after.length < WII_REMOTE_SLOT_COUNT) {
            throw new RangeError(`Dolphin exposed ${after.length} enabled Wii Remote source controls after applying changes, expected at least ${WII_REMOTE_SLOT_COUNT}`);
        }
        for (const [port, snapshot] of after.entries()) {
            const observed = snapshot.value ?? snapshot.name;
            if (observed !== WII_REMOTE_SOURCE_NAMES[current[port]]) {
                throw new Error(`Dolphin Wii Remote ${port + 1} source is ${JSON.stringify(observed)}, expected ${JSON.stringify(WII_REMOTE_SOURCE_NAMES[current[port]])}`);
            }
        }
        console.info(`polymer dolphin: UIA Wii sources applied=${JSON.stringify(after)}`);
        console.info(`polymer dolphin: UIA controller configuration timings=${JSON.stringify({
            settingsReadyMs: settingsReadyAt - automationStarted,
            sourcesMs: sourcesAppliedAt - sourcesStarted,
            mappingWindowsMs: mappingWindowsAppliedAt - sourcesAppliedAt,
            verificationMs: Date.now() - mappingWindowsAppliedAt,
            reloadedPorts,
        })}`);
    } finally {
        await settings.locator(DOLPHIN_WINDOW_CLOSE_SELECTOR).nth(1).press();
    }
}

export const onPluginLoad = () => runtime.ready();

export const onUpdateContents = async () => runtime.update([await runtime.release("dolphin")]);

export const onLaunch = async (args: EmulatorLaunchArgs<Options, Readonly<{ nand?: Storage, slotA?: Storage, slotB?: Storage }>>) => {
    const gameName = args.launchSet[0].package.filename;
    const isWii = args.console === "NINTENDO_WII";
    const controllerTopology = pointerTopology(args.controllerTopology);
    // Wii WADs are installed into the selected NAND before onLaunch and
    // must continue to boot by title ID. Disc images instead need to remain
    // visible as files and be passed to Dolphin with -e.
    const launchesNandTitle = isWii && !isDiscImage(gameName);

    let dolphin: DirectoryResource = await runtime.launch();
    if (isMacos) {
        for await (const entry of dolphin) {
            if (entry.kind === "directory" && entry.name === "Dolphin.app") dolphin = entry;
        }
    }
    args.filesystem.mount(isMacos ? "/Dolphin.app" : "/Dolphin", dolphin, { mode: "rx" });
    args.filesystem.mount("/User/StateSaves", args.saveStates.directory, { mode: "rwx" });
    args.filesystem.mount("/User/Logs/dolphin.log", new Uint8Array(), { mode: "rw" });
    if (args.storage.slotA) {
        args.filesystem.mount("/MemoryCard/USA", args.storage.slotA, {
            mode: "rwx",
            format: "dolphin",
        });
    }
    if (isWii) {
        if (!args.storage.nand) {
            throw new TypeError("a Wii launch requires installed NAND storage");
        }
        args.filesystem.mount("/User/Wii", args.storage.nand, { mode: "rwx" });
    }
    const discPaths = launchesNandTitle ? [] : args.launchSet.length > 1
        ? args.launchSet.map((disc, index) => args.filesystem.mount(`/Game/Disc${index}`, disc.package, { mode: "rx" }))
        : [args.filesystem.mount("/Game", args.launchSet[0].package, { mode: "rx" })];
    const gamePath = discPaths.length > 1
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
    args.configuration.options().gfx.settings.aspect_ratio = "Stretch";
    args.configuration.options().gfx.settings.internal_resolution = internalResolution(args.userConfiguration);
    args.configuration.options().gfx.settings.shader_compilation_mode = shaderCompilation(args.userConfiguration);
    args.configuration.options().gfx.hardware.vsync = args.userConfiguration?.graphics?.vsync === true;
    options.core.emulation_speed = frameLimit(args.userConfiguration) / 100;
    options.core.gci_folder_a_path = args.filesystem.path("/MemoryCard/USA");
    // Dolphin disables save states by default in current development builds.
    // Polymer uses them for both explicit state slots and quick resume.
    options.core.enable_save_states = true;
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
        options.general.nand_root_path = args.filesystem.path("/User/Wii");
    }
    // Polymer owns the focused host window while Dolphin renders through an
    // isolated capture surface. Dolphin must continue polling the injected
    // virtual controller while its own hidden window is not foreground.
    options.input.background_input = true;
    // NKit images trigger a modal warning before emulation starts. Polymer
    // launches Dolphin unattended, so the warning must never block startup.
    options.interface.confirm_stop = false;
    options.interface.skip_n_kit_warning = true;

    const achievements = args.configuration.options().achievements;
    const account = args.retroAchievements && await credentials.get("retroachievements");
    achievements.enabled = Boolean(account);
    if (args.retroAchievements && account) {
        achievements.username = account.username;
        achievements.api_token = account.secrets.token;
        achievements.hardcore_enabled = account.options.hardcore === true;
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
    const quickResume = quickResumeEnabled(args.userConfiguration) && !isNKit(args.launchSet[0].package.filename)
        ? args.saveStates.quickResume
        : null;
    const argv = ["-u", args.filesystem.path("/User")];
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
    controllerChannel = new Channel();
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
    args.filesystem.mount("/User", configuration, { mode: "rw" });

    return {
        command: args.filesystem.path(isMacos ? "/Dolphin.app/Contents/MacOS/Dolphin" : "/Dolphin/Dolphin.exe"),
        workingDirectory: args.filesystem.path(isMacos ? "/Dolphin.app/Contents/MacOS" : "/Dolphin"),
        env: isMacos ? [] : [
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
            input: isMacos ? ["sdl3"] : ["sdl3", "bluetooth-api-win32"],
            scripts: controllerChannel ? [qtDialogs, { script: controllers, channel: controllerChannel }] : [],
        },
        controllerTopology,
        surfaces: [
            {
                index: 0,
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

export const onPauseResume = (context: PauseResumeContext) => {
    context.actions.pause?.activate();
};

function nativeSlot(slot: number): number {
    if (!Number.isInteger(slot) || slot < 0 || slot >= 10) {
        throw new RangeError(`Dolphin save-state slot ${slot} is outside the supported range`);
    }
    return slot + 1;
}

async function removeNativeState(directory: DirectoryResource, slot: number): Promise<void> {
    const suffix = `.s${slot.toString().padStart(2, "0")}`;
    for await (const entry of directory) {
        if (entry.kind === "file" && entry.name.toLowerCase().endsWith(suffix)) {
            await directory.remove(entry.name);
        }
    }
}

async function awaitNativeState(directory: DirectoryResource, slot: number): Promise<FileEntry> {
    const suffix = `.s${slot.toString().padStart(2, "0")}`;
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

function activateStateAction(actions: Actions, operation: "load" | "save", slot: number): void {
    const name = `${operation}_state_${slot}`;
    const action = actions[name];
    if (!action) throw new Error(`Dolphin action '${name}' is unavailable`);
    action.activate();
}

export const onStateSave = async (context: StateContext) => {
    const slot = nativeSlot(context.slot);
    await removeNativeState(context.directory, slot);
    activateStateAction(context.actions, "save", slot);
    await awaitNativeState(context.directory, slot);
}

export const onStateResume = (context: StateContext) => {
    const slot = nativeSlot(context.slot);
    activateStateAction(context.actions, "load", slot);
}

export const onQuit = async (context: QuitContext): Promise<FileEntry | null> => {
    if (!quickResumeEnabled(context.userConfiguration) || isNKit(context.package.filename)) return null;
    const slot = 10;
    await removeNativeState(context.directory, slot);
    activateStateAction(context.actions, "save", slot);
    return await awaitNativeState(context.directory, slot);
}

export default {
    onPluginLoad,
    onUpdateContents,
    onConfigure,
    onLaunch,
    onPauseResume,
    onStateSave,
    onStateResume,
    onQuit,
    onControllerChanged,
    onParseHotkey,
}
