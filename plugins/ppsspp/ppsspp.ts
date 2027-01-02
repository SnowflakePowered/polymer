import { credentials } from "polymer:credentials";
import { caches, config, installed } from "polymer:plugin";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { graphicsApis, osIdentifier } from "polymer:sys";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@0.1.1";
import type {
    Actions, ConfigurationResult, DirectoryResource, EmulatorLaunchArgs, FileEntry, GraphicsHook, Package, PauseResumeContext,
    QuitContext, StateContext, Storage, UserConfiguration,
} from "polymer:api";
import { HotkeyParser } from "pkg:hotkeys.ts";
import { android } from "pkg:hooks/android/android.ts";
import androidInput from "pkg:hooks/android/input.toml";
import { actions as actionHooks } from "pkg:hooks/actions.ts";
import { Channel } from "polymer:channel";

const isLinux = osIdentifier.startsWith("linux-");
const isAndroid = osIdentifier.startsWith("android-");

const SLOT_COUNT = 11;
const QUICK_RESUME_SLOT = 10;

class StateSlots {
    static current = 0;
    static paused = false;
    static script: Channel | null = null;

    static async save(actions: Actions, directory: DirectoryResource, slot: number): Promise<FileEntry> {
        await StateSlots.remove(directory, slot);
        await StateSlots.run(actions, "save", slot);
        return await StateSlots.await(directory, slot);
    }

    static load(actions: Actions, slot: number): Promise<void> {
        return StateSlots.run(actions, "load", slot);
    }

    /** Picks `slot` and saves or loads it: through the hook script's menu commands where there is one, otherwise through hotkeys. */
    static async run(actions: Actions, operation: "save" | "load", slot: number): Promise<void> {
        const request = new TextEncoder().encode(JSON.stringify({ action: `${operation}_state_${slot}` }));
        if (StateSlots.script && (await StateSlots.script.request(request))[0] !== 0) {
            StateSlots.current = slot;
            return;
        }
        await StateSlots.select(actions, slot);
        StateSlots.activate(actions, `${operation}_state`);
    }

    static async select(actions: Actions, slot: number): Promise<void> {
        if (!Number.isInteger(slot) || slot < 0 || slot >= SLOT_COUNT) {
            throw new RangeError(`PPSSPP save-state slot ${slot} is outside the supported range`);
        }
        for (; StateSlots.current !== slot; StateSlots.current = (StateSlots.current + 1) % SLOT_COUNT) {
            StateSlots.activate(actions, "next_slot");
            await new Promise(resolve => setTimeout(resolve, 50));
        }
    }

    static activate(actions: Actions, name: string): void {
        const action = actions[name];
        if (!action) throw new Error(`PPSSPP action '${name}' is unavailable`);
        action.activate();
    }

    static async remove(directory: DirectoryResource, slot: number): Promise<void> {
        for await (const entry of directory) {
            if (entry.kind === "file" && entry.name.toLowerCase().endsWith(`_${slot}.ppst`)) {
                await directory.remove(entry.name);
            }
        }
    }

    static async await(directory: DirectoryResource, slot: number): Promise<FileEntry> {
        const deadline = Date.now() + 25_000;
        do {
            for await (const entry of directory) {
                if (entry.kind === "file" && entry.name.toLowerCase().endsWith(`_${slot}.ppst`)) return entry;
            }
            await new Promise(resolve => setTimeout(resolve, 50));
        } while (Date.now() < deadline);
        throw new Error(`PPSSPP did not create save-state slot ${slot}`);
    }
}

const runtime = new EmulatorUpdates({
    name: "PPSSPP",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "stable"),
    connect,
    download,
    unarchive,
    Job,
});

export const onPluginLoad = () => runtime.ready();

const updates = runtime.callbacks("ppsspp");

const cheatsApi = "https://api.github.com/repos/Darthagnon/my-psp-cheats/commits/master";

export async function* onCheckUpdates(query: { kind: string }) {
    if (query.kind !== "contents") return;
    if (!installed) yield* updates.onCheckUpdates(query);
    const response = await fetch(cheatsApi);
    if (!response.ok) return;
    const { sha } = await response.json();
    if (!/^[a-f0-9]{40}$/.test(sha)) return;
    yield { kind: "contents" as const, id: "cwcheat", label: "CWCheat database", version: sha, source: { version: sha } };
}

export async function onFetchUpdate(candidate: Parameters<typeof updates.onFetchUpdate>[0]) {
    if (candidate.id !== "cwcheat") return updates.onFetchUpdate(candidate);
    if (!/^[a-f0-9]{40}$/.test(candidate.version)) throw new Error("Invalid cheat database version");
    const url = "https://raw.githubusercontent.com/Darthagnon/my-psp-cheats/" + candidate.version + "/seplugins/cheat.db";
    const file = caches.codes.open(candidate.version + ".db");
    await download(url, file, { maxByteLength: 16777216 });
    if (!/^_S /m.test(await file.text())) throw new Error("Unexpected cheat database format");
    const writer = caches.codes.open("active", { write: true, create: true, truncate: true }).writable!.getWriter();
    await writer.write(candidate.version);
    await writer.close();
}

export async function databaseCodes({ game }: Pick<import("polymer:api").CodeListArgs, "game">) {
    const serial = game.serial?.replace("-", "");
    if (!serial) return {};
    for await (const entry of caches.codes) {
        if (entry.kind !== "file" || entry.name !== "active") continue;
        const version = await entry.text();
        if (!/^[a-f0-9]{40}$/.test(version)) return {};
        const text = await caches.codes.open(version + ".db", { read: true }).text();
        const section = text.split(/^_S\s+/m).find(s => s.split(/\s/, 1)[0].replace("-", "") === serial);
        const codes = cwCheats(section ?? "").map((code, index) => ({
            ...code, id: index + "/" + code.name, source: "database", category: "cheat", hardcore: "blocked",
        }));
        return { cwcheat: codes };
    }
    return {};
}

const GRAPHICS_APIS = ([
    { hook: "d3d11", label: "Direct3D 11", value: "DIRECT3D11" },
    { hook: "vulkan", label: "Vulkan", value: "VULKAN" },
    { hook: "opengl", label: "OpenGL", value: "OPENGL" },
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

const VSYNC_OPTION = {
    key: "vsync",
    title: "VSync",
    description: "Synchronize frames to the display's refresh rate to prevent tearing.",
    type: "bool",
    default: true,
} as const;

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

const CONTROL_GROUP = {
    key: "control",
    title: "Controls",
    options: [{
        key: "tilt",
        title: "Tilt",
        description: "Tilt the controller to move the analog stick.",
        type: "bool",
        default: false,
    }],
} as const;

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
    schema: "ppsspp/v1",
    groups: [
        { key: "graphics", title: "Graphics", options: [...(GRAPHICS_APIS.length > 1 ? [GRAPHICS_API_OPTION] : []), VSYNC_OPTION] },
        { key: "cpu", title: "CPU", options: [CPU_CLOCK_OPTION] },
        ...(isAndroid ? [CONTROL_GROUP] : []),
        ACHIEVEMENTS_GROUP,
    ],
    values: {
        graphics: { api: graphicsApi(userConfiguration)?.hook ?? null, vsync: userConfiguration?.graphics?.vsync !== false },
        cpu: { clock: cpuClock(userConfiguration) },
        control: { tilt: userConfiguration?.control?.tilt === true },
        achievements: { retroachievements: userConfiguration?.achievements?.retroachievements === true },
    },
});

export const onLaunch = async (args: EmulatorLaunchArgs<{
    general: { EnableCheats: boolean, FullscreenOnDoubleclick: boolean, StateSlot: number },
    graphics: { ReplaceTextures: boolean, GraphicsBackend: string, DisabledGraphicsBackends: string, VerticalSync: boolean },
    cpu: { CPUSpeed: number },
    control: { TiltInputEnabled: boolean },
    achievements: { AchievementsEnable: boolean, AchievementsChallengeMode: boolean, AchievementsUserName: string, AchievementsHost: string },
}, Readonly<{ ms0?: Storage }>>) => {
    if (!args.storage.ms0) {
        throw new Error("Select a PSP memory stick and save repository before launching PPSSPP.");
    }
    const fs = args.filesystem;
    let ppsspp: DirectoryResource | FileEntry = installed?.apk ?? await runtime.launch();
    if (ppsspp.kind === "directory" && (isLinux || isAndroid)) {
        for await (const entry of ppsspp) {
            if (entry.kind === "file" && /\.(appimage|apk)$/i.test(entry.name)) ppsspp = entry;
        }
    }
    const memstick = isAndroid ? "/Memstick" : "/PPSSPP/memstick";
    fs.mount(isAndroid ? "/PPSSPP.apk" : "/PPSSPP", ppsspp, { mode: "rx" });
    fs.mount(memstick, args.storage.ms0, { mode: "rwx" });
    fs.mount(`${memstick}/PSP/PPSSPP_STATE`, args.saveStates.directory, { mode: "rwx" });
    fs.mount(isAndroid ? "/android" : "/User");
    if (isAndroid) {
        const files = `/android/data/guests/${installed?.name ?? "org.ppsspp.ppsspp"}/files`;
        fs.mount(`${files}/memstick_dir.txt`, new TextEncoder().encode(fs.path(memstick)), { mode: "rw" });
    }
    const game = fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });
    const options = args.configuration.options().general;
    options.FullscreenOnDoubleclick = false;
    options.StateSlot = 0;
    const api = graphicsApi(args.userConfiguration);
    for (const mod of args.mods) if (mod.format === "ppsspp.textures") {
        fs.mount(memstick + "/PSP/TEXTURES/" + mod.title, mod.root, { mode: "rx" });
        args.configuration.options().graphics.ReplaceTextures = true;
    }
    args.configuration.options().graphics.GraphicsBackend = api.value;
    args.configuration.options().graphics.DisabledGraphicsBackends = api.hook === "vulkan" ? "" : "VULKAN";
    args.configuration.options().graphics.VerticalSync =args.userConfiguration?.graphics?.vsync !== false;
    args.configuration.options().cpu.CPUSpeed = cpuClock(args.userConfiguration) === 100
        ? 0
        : Math.round(2.22 * cpuClock(args.userConfiguration));
    args.configuration.options().control.TiltInputEnabled = isAndroid && args.userConfiguration?.control?.tilt === true;
    const account = args.retroAchievements && await credentials.get("retroachievements");
    const achievements = args.configuration.options().achievements;
    achievements.AchievementsEnable = Boolean(account);
    if (args.retroAchievements && account) {
        achievements.AchievementsChallengeMode = args.retroAchievements.hardcore;
        achievements.AchievementsUserName = account.username;
        achievements.AchievementsHost = args.retroAchievements.host;
        fs.mount(`${memstick}/PSP/SYSTEM/ppsspp_retroachievements.dat`, new TextEncoder().encode(account.secrets.token), { mode: "rw" });
    }
    StateSlots.current = 0;
    StateSlots.paused = false;
    for (const [name, bytes] of Object.entries(args.configuration.render())) {
        fs.mount(`${memstick}/PSP/SYSTEM/${name}`, bytes, { mode: "rw" });
    }
    const quickResume = args.saveStates.quickResume;
    const state = quickResume ? fs.mount("/QuickResume/state.ppst", quickResume.state, { mode: "r" }) : null;
    StateSlots.script = isLinux ? null : new Channel();
    if (isAndroid) {
        return {
            command: fs.path("/PPSSPP.apk"),
            intent: {
                activity: "org.ppsspp.ppsspp.PpssppActivity",
                action: "android.intent.action.VIEW",
                data: game,
                extras: state ? { "org.ppsspp.ppsspp.Args": `--state=${state}` } : {},
            },
            hooks: { graphics: [api.hook], input: [], scripts: [{ script: android, input: androidInput, channel: StateSlots.script! }] },
            surfaces: [{ index: 0, resolution: [480, 272], pattern: "^PPSSPP" }],
            quickResume,
        };
    }
    const argv = isLinux ? [`--memstick=${fs.path(memstick)}`, game] : [game];
    if (state) {
        argv.push(`--state=${state}`);
    }

    return {
        command: fs.path(isLinux ? "/PPSSPP/bin/PPSSPPSDL" : "/PPSSPP/PPSSPPWindows64.exe"),
        workingDirectory: fs.path("/PPSSPP"),
        argv,
        env: isLinux ? [["HOME", fs.path("/User")], ["XDG_CONFIG_HOME", fs.path("/User/.config")]] : [["USERPROFILE", fs.path("/User")], ["APPDATA", fs.path("/User/AppData/Roaming")],
            ["LOCALAPPDATA", fs.path("/User/AppData/Local")], ["TEMP", fs.path("/User/Temp")],
            ["TMP", fs.path("/User/Temp")]],
        isolate: true,
        hooks: {
            graphics: [api.hook],
            input: [isLinux ? "sdl3" : "xinput"],
            scripts: StateSlots.script ? [{ script: actionHooks, channel: StateSlots.script }] : [],
        },
        surfaces: [{ index: 0, resolution: [480, 272], pattern: "^PPSSPP" }],
        quickResume,
    };
};

export const onParseHotkey = (expression: string) => HotkeyParser.parse(expression);

export const onPauseResume = async (context: PauseResumeContext) => {
    const paused = context.pauseState === "pause";
    if (paused === StateSlots.paused) return;
    StateSlots.paused = paused;
    const request = new TextEncoder().encode(JSON.stringify({ action: "pause", paused }));
    if (StateSlots.script && (await StateSlots.script.request(request))[0] !== 0) return;
    StateSlots.activate(context.actions, "pause");
};

export const onStateSave = async (context: StateContext) => {
    await StateSlots.save(context.actions, context.directory, context.slot);
};

export const onStateResume = (context: StateContext) => StateSlots.load(context.actions, context.slot);

export const onQuit = (context: QuitContext) => StateSlots.save(context.actions, context.directory, QUICK_RESUME_SLOT);

export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch, onParseHotkey, onPauseResume, onStateSave, onStateResume, onQuit };

function cwCheats(text: string) {
    return text.split(/^_C[01]\s+/m).slice(1).flatMap(group => {
        const [name, ...lines] = group.split(/\r?\n/);
        const body = lines.filter(line => /^_L\s+0x[\da-f]+\s+0x[\da-f]+/i.test(line)).join("\n");
        return body ? [{ id: name, name, body }] : [];
    });
}

export async function listCodes({ file }: import("polymer:api").CodeListArgs) {
    return cwCheats(await file.text());
}

export function applyCodes(args: Parameters<typeof onLaunch>[0]) {
    const id = args.launchSet[0].package.serial?.replace("-", "");
    if (!id || !/^[a-z]{4}\d{5}$/i.test(id)) throw new Error("Missing PSP game ID");
    args.configuration.options().general.EnableCheats = true;
    const path = isAndroid ? "/Memstick" : "/PPSSPP/memstick";
    const body = args.codes.map((c, i) => "_C1 Polymer " + i + "\n" + c.body).join("\n");
    args.filesystem.mount(path + "/PSP/Cheats/" + id + ".ini", new TextEncoder().encode(body), { mode: "r" });
}
