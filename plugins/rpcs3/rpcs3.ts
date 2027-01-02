import { parse } from "jsr:@std/yaml@^1";
import { Channel } from "polymer:channel";
import { caches, config } from "polymer:plugin";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { graphicsApis, osIdentifier } from "polymer:sys";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@0.1.1";
import { qtDialogs } from "jsr:@polymer-fe/qt-dialogs@^0.2.0";
import { actions as actionHooks } from "pkg:hooks/actions.ts";
import { osk } from "pkg:hooks/osk.ts";
import type { ConfigurationResult, DirEntry, DirectoryResource, EmulatorLaunchArgs, FileEntry, GraphicsHook, Package, PauseResumeContext, QuitContext, SaveCheckpointContext, Storage, UserConfiguration } from "polymer:api";

const isMacos = osIdentifier.startsWith("macos-");
const isLinux = osIdentifier.startsWith("linux-");

let script: Channel | null = null;

const SAVESTATE_DEADLINE_MS = 25_000;

class Savestates {
    static matches(entry: DirEntry): entry is FileEntry {
        return entry.kind === "file" && /\.SAVESTAT(\.zst)?$/i.test(entry.name);
    }

    static async find(directory: DirectoryResource): Promise<FileEntry | null> {
        for await (const entry of directory) {
            const found = entry.kind === "directory" ? await Savestates.find(entry) : Savestates.matches(entry) ? entry : null;
            if (found) return found;
        }
        return null;
    }

    static async clear(directory: DirectoryResource): Promise<void> {
        for await (const entry of directory) {
            if (entry.kind === "directory") await Savestates.clear(entry);
            else if (Savestates.matches(entry)) await directory.remove(entry.name);
        }
    }
}

const runtime = new EmulatorUpdates({
    name: "RPCS3",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "stable"),
    connect,
    download,
    unarchive,
    Job,
});

export const onPluginLoad = () => runtime.ready();

const updates = runtime.callbacks("rpcs3");
const patchApi = "https://rpcs3.net/compatibility?patch&api=v1&v=1.2";

async function patchDatabase() {
    const response = await fetch(patchApi);
    if (!response.ok) throw new Error("Patch database unavailable");
    const data = await response.json();
    if (data.return_code !== 0 || data.version !== "1.2" || !/^[a-f0-9]{64}$/i.test(data.sha256)
        || typeof data.patch !== "string" || data.patch.length > 33554432) throw new Error("Invalid patch database");
    return { version: String(data.sha256).toLowerCase(), patch: String(data.patch) };
}

export async function* onCheckUpdates(query: { kind: string }) {
    if (query.kind !== "contents") return;
    yield* updates.onCheckUpdates(query);
    const { version } = await patchDatabase();
    yield { kind: "contents" as const, id: "patches", label: "RPCS3 patches", version, source: { version } };
}

export async function onFetchUpdate(candidate: Parameters<typeof updates.onFetchUpdate>[0]) {
    if (candidate.id !== "patches") return updates.onFetchUpdate(candidate);
    const { version, patch } = await patchDatabase();
    if (version !== candidate.version) throw new Error("Patch database changed. Check for updates again.");
    const file = caches.codes.open(version + ".yml", { read: true, write: true, create: true, truncate: true });
    const writer = file.writable!.getWriter();
    await writer.write(patch);
    await writer.close();
    if ((await file.digest("sha2")).toLowerCase() !== version) throw new Error("Patch database digest mismatch");
    const active = caches.codes.open("active", { write: true, create: true, truncate: true }).writable!.getWriter();
    await active.write(version);
    await active.close();
}

export async function databaseCodes({ game }: Pick<import("polymer:api").CodeListArgs, "game">) {
    for await (const entry of caches.codes) {
        if (entry.kind !== "file" || entry.name !== "active") continue;
        const version = await entry.text();
        if (!/^[a-f0-9]{64}$/.test(version)) return {};
        const file = caches.codes.open(version + ".yml", { read: true });
        const codes = patches(await file.text(), game).map(code => ({
            ...code, source: "database", category: "enhancement", hardcore: "blocked",
        }));
        return { rpcs3: codes };
    }
    return {};
}

const GRAPHICS_APIS = ([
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

const SHADER_MODES = [
    { key: "Async Recompiler with Shader Interpreter", label: "Async with Shader Interpreter" },
    { key: "Async Recompiler (multi-threaded)", label: "Async (multi-threaded)" },
    { key: "Legacy Recompiler (single-threaded)", label: "Legacy (single-threaded)" },
    { key: "Shader Interpreter only", label: "Shader Interpreter only" },
];

function shaderMode(configuration?: UserConfiguration): string {
    const value = configuration?.graphics?.shaderMode;
    return SHADER_MODES.find(mode => mode.key === value)?.key ?? SHADER_MODES[0].key;
}

export const onConfigure = (_pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
    schema: "rpcs3/v1",
    groups: [{
        key: "graphics",
        title: "Graphics",
        options: [...(GRAPHICS_APIS.length > 1 ? [GRAPHICS_API_OPTION] : []), {
            key: "shaderMode",
            title: "Shader Mode",
            description: "How shaders are compiled. The async modes reduce stutter.",
            type: "select",
            default: SHADER_MODES[0].key,
            choices: SHADER_MODES,
        }],
    }],
    values: {
        graphics: {
            ...(GRAPHICS_APIS.length > 1 ? { api: graphicsApi(userConfiguration)?.hook ?? null } : {}),
            shaderMode: shaderMode(userConfiguration),
        },
    },
});

export const onLaunch = async (args: EmulatorLaunchArgs<{
    video: { Renderer: string, "Shader Mode": string },
    core: { "SPU Decoder": string },
    vfs: Record<"/dev_hdd0/" | "/dev_hdd1/" | "/dev_flash/" | "/dev_flash2/" | "/dev_flash3/", string>,
}, Readonly<{ hdd?: Storage, flash?: Storage }>>) => {
    if (!args.storage.hdd) {
        throw new Error("Select a PlayStation 3 NAND and save repository for the HDD, and install system software before launching RPCS3.");
    }
    const fs = args.filesystem;
    let rpcs3: DirectoryResource | FileEntry = await runtime.launch();
    for await (const entry of rpcs3) {
        if (isMacos && entry.kind === "directory" && entry.name === "RPCS3.app") rpcs3 = entry;
        if (isLinux && entry.kind === "file" && /\.appimage$/i.test(entry.name)) rpcs3 = entry;
    }
    const root = isMacos ? "/User/Library/Application Support/rpcs3" : isLinux ? "/User/.config/rpcs3" : "/RPCS3";
    const cache = isMacos ? "/User/Library/Caches/rpcs3" : "/User/.cache/rpcs3";
    fs.mount(isMacos ? "/RPCS3.app" : "/RPCS3", rpcs3, { mode: "rx" });
    fs.mount("/Storage/hdd", args.storage.hdd, { mode: "rwx" });
    if (args.storage.flash) fs.mount("/Storage/flash", args.storage.flash, { mode: "rwx" });
    // The PS3 NAND contains both HDD and flash trees; a separate flash selection
    // is optional and overrides only the firmware partitions.
    const flash = args.storage.flash ? "/Storage/flash" : "/Storage/hdd";
    fs.mount("/User");
    if (isMacos || isLinux) {
        fs.mount(root);
        fs.mount(cache);
        fs.mount(`${cache}/cache`, caches.cache, { mode: "rwx" });
        fs.mount(`${root}/GuiConfigs/CurrentSettings.ini`, new TextEncoder().encode("[main_window]\ninfoBoxEnabledWelcome=false\n"), { mode: "rw" });
        if (isMacos) args.configuration.options().core["SPU Decoder"] = "Interpreter (static)";
    } else {
        fs.mount("/RPCS3/cache", caches.cache, { mode: "rwx" });
        for (const dir of ["config", "GuiConfigs", "captures", "dev_hdd1", "log"]) fs.mount(`/RPCS3/${dir}`);
        for (const file of ["RPCS3.buf", "RPCS3.log", "RPCS3.log.gz", "TTY.log"]) fs.mount(`/RPCS3/${file}`, new Uint8Array(), { mode: "rw" });
        fs.mount("/User/Temp");
        fs.mount("/User/AppData/Local", caches.driver, { mode: "rwx" });
    }
    fs.mount(`${root}/savestates`, args.saveStates.directory, { mode: "rwx" });
    const quickResume = args.saveStates.quickResume;
    const installed = args.launchSet[0].package.installed;
    if (!installed && args.launchSet[0].package.uri.startsWith("artifact://")) {
        throw new Error("The installed PS3 title has no bootable location.");
    }
    const game = installed
        ? fs.path(`/Storage/${installed.device}/${installed.path}/${installed.entrypoint}`)
        : fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });
    const vfs = args.configuration.options().vfs;
    vfs["/dev_hdd0/"] = `${fs.path("/Storage/hdd/dev_hdd0")}/`;
    vfs["/dev_hdd1/"] = `${fs.path(`${root}/dev_hdd1`)}/`;
    vfs["/dev_flash/"] = `${fs.path(`${flash}/dev_flash`)}/`;
    vfs["/dev_flash2/"] = `${fs.path(`${flash}/dev_flash2`)}/`;
    vfs["/dev_flash3/"] = `${fs.path(`${flash}/dev_flash3`)}/`;
    const api = graphicsApi(args.userConfiguration);
    args.configuration.options().video.Renderer = api.value;
    args.configuration.options().video["Shader Mode"] = shaderMode(args.userConfiguration);
    for (const [name, bytes] of Object.entries(args.configuration.render())) {
        fs.mount(`${root}/${isMacos || isLinux ? name.replace(/^config\//, "") : name}`, bytes, { mode: "rw" });
    }
    script = isMacos || isLinux ? null : new Channel();
    const boot = quickResume ? fs.mount("/QuickResume/state.SAVESTAT.zst", quickResume.state, { mode: "r" }) : game;
    return {
        command: fs.path(isMacos ? "/RPCS3.app/Contents/MacOS/rpcs3" : isLinux ? "/RPCS3/usr/bin/rpcs3" : "/RPCS3/rpcs3.exe"),
        workingDirectory: fs.path(isMacos ? "/RPCS3.app/Contents/MacOS" : isLinux ? "/RPCS3/usr/bin" : "/RPCS3"),
        argv: ["--no-gui", "--user-id", "00000001", "--config", fs.path(`${root}/config.yml`), boot],
        env: isMacos ? [["HOME", fs.path("/User")], ["VK_DRIVER_FILES", fs.path("/RPCS3.app/Contents/Resources/vulkan/icd.d/MoltenVK_icd.json")]]
            : isLinux ? [["HOME", fs.path("/User")], ["XDG_CONFIG_HOME", fs.path("/User/.config")], ["XDG_CACHE_HOME", fs.path("/User/.cache")]] : [["USERPROFILE", fs.path("/User")], ["APPDATA", fs.path("/User/AppData/Roaming")],
            ["LOCALAPPDATA", fs.path("/User/AppData/Local")], ["TEMP", fs.path("/User/Temp")],
            ["TMP", fs.path("/User/Temp")]],
        isolate: false,
        hooks: { graphics: [api.hook], input: ["sdl3"], scripts: [qtDialogs, osk, ...script ? [{ script: actionHooks, channel: script }] : []] },
        surfaces: [{ index: 0, resolution: [1280, 720], pattern: `RPCS3|FPS.*${api.value}` }],
        quickResume,
    };
};

export const onSaveCheckpoint = ({ storage, changed }: SaveCheckpointContext) =>
    storage !== "hdd" || !changed.some(({ path }) =>
        path.split("/").some((part) => part.startsWith(".working_") || part.startsWith(".backup_")));

export const onPauseResume = async ({ pauseState }: PauseResumeContext) => {
    const request = new TextEncoder().encode(JSON.stringify({ action: "pause", paused: pauseState === "pause" }));
    if (!script || (await script.request(request))[0] === 0) throw new Error(`RPCS3 could not ${pauseState} the game`);
};

export const onQuit = async ({ directory }: QuitContext) => {
    if (!script) throw new Error("RPCS3 saves a quick resume state only on Windows");
    await Savestates.clear(directory);
    const request = new TextEncoder().encode(JSON.stringify({ action: "savestate" }));
    if ((await script.request(request))[0] === 0) throw new Error("RPCS3 could not start a savestate");
    const deadline = Date.now() + SAVESTATE_DEADLINE_MS;
    do {
        const saved = await Savestates.find(directory);
        if (saved) return saved;
        await new Promise(resolve => setTimeout(resolve, 100));
    } while (Date.now() < deadline);
    throw new Error("RPCS3 did not write a savestate");
};

export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch, onPauseResume, onQuit, onSaveCheckpoint };

export async function listCodes({ file, game }: import("polymer:api").CodeListArgs) {
    return patches(await file.text(), game);
}

function patches(text: string, game: import("polymer:api").CodeListArgs["game"]) {
    const document = parse(text);
    const entries = [];
    const serial = game.serial?.replace("-", "");
    if (!serial) return [];
    for (const [hash, descriptions] of Object.entries<any>(document)) {
        if (!/^(PPU|SPU)-[a-f0-9]+$/i.test(hash)) continue;
        for (const [name, patch] of Object.entries<any>(descriptions)) {
            for (const [title, games] of Object.entries<any>(patch.Games ?? {})) {
                if (!Array.isArray(games[serial])) continue;
                entries.push({ id: JSON.stringify([hash, name, title]), name, body: JSON.stringify({ hash, title, serial, patch }) });
            }
        }
    }
    return entries;
}

export function applyCodes(args: Parameters<typeof onLaunch>[0]) {
    const data: Record<string, any> = { Version: "1.2" };
    const enabled: Record<string, any> = {};
    let serial = "";
    for (const [i, code] of args.codes.entries()) {
        const item = JSON.parse(code.body);
        serial = item.serial;
        if (!/^[A-Z]{4}[0-9]{5}$/.test(serial)) throw new Error("Invalid patch serial");
        const name = "Polymer " + i;
        (data[item.hash] ??= {})[name] = item.patch;
        const versions = item.patch.Games[item.title][serial];
        const values = Object.fromEntries(versions.map((v: string) => [v, { Enabled: true }]));
        (enabled[item.hash] ??= {})[name] = { [item.title]: { [serial]: values } };
    }
    const root = isMacos ? "/User/Library/Application Support/rpcs3" : isLinux ? "/User/.config/rpcs3" : "/RPCS3";
    const mount = (path: string, value: unknown) => args.filesystem.mount(root + path, new TextEncoder().encode(JSON.stringify(value)), { mode: "r" });
    mount("/patches/" + serial + "_patch.yml", data);
    mount(isMacos || isLinux ? "/patch_config.yml" : "/config/patch_config.yml", enabled);
}
