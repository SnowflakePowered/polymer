import { caches, config } from "polymer:plugin";
import { Channel } from "polymer:channel";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { osIdentifier } from "polymer:sys";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@0.1.2";
import type {
    ConfigurationResult, DirectoryResource, EmulatorLaunchArgs, FileEntry, Package, PauseResumeContext, SaveCheckpointContext,
    Storage, UserConfiguration,
} from "polymer:api";
import { android } from "pkg:hooks/android/android.ts";
import androidInput from "pkg:hooks/android/input.toml";
import { SWKBD_RPL } from "pkg:swkbd.ts";

const PACKAGE = "info.cemu.cemu.watermelonu";
const SWKBD = "/Cemu/mlc01/sys/title/0005001b/1004f000/content/00/swkbd";

let script: Channel | null = null;

const runtime = new EmulatorUpdates({
    name: "WatermelonU",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "stable"),
    connect,
    download,
    unarchive,
    Job,
});

export const onPluginLoad = () => runtime.ready();

export const { onCheckUpdates, onFetchUpdate } = runtime.callbacks("watermelonu");

export const onConfigure = (_pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
    schema: "watermelonu/v1",
    groups: [{
        key: "graphics",
        title: "Graphics",
        options: [{
            key: "asyncShaders",
            title: "Async Shader Compile",
            description: "Compile shaders in the background to reduce stutter.",
            type: "bool",
            default: true,
        }, {
            key: "vsync",
            title: "VSync",
            description: "Synchronize frames to the display's refresh rate to prevent tearing.",
            type: "bool",
            default: false,
        }],
    }],
    values: {
        graphics: {
            asyncShaders: userConfiguration?.graphics?.asyncShaders !== false,
            vsync: userConfiguration?.graphics?.vsync === true,
        },
    },
});

export const onLaunch = async (args: EmulatorLaunchArgs<
    { graphic: { async_compile: boolean, vsync: number } },
    Readonly<{ mlc?: Storage }>
>) => {
    const fs = args.filesystem;
    const encode = (text: string) => new TextEncoder().encode(text);
    const options = args.configuration.options().graphic;
    options.async_compile = args.userConfiguration?.graphics?.asyncShaders !== false;
    options.vsync = args.userConfiguration?.graphics?.vsync === true ? 1 : 0;

    let watermelonu: DirectoryResource | FileEntry = await runtime.launch();
    for await (const entry of watermelonu) {
        if (entry.kind === "file" && /\.apk$/i.test(entry.name)) watermelonu = entry;
    }
    fs.mount("/WatermelonU.apk", watermelonu, { mode: "rx" });
    fs.mount("/android");
    fs.mount("/Cemu");
    fs.mount("/Cemu/data", caches.data, { mode: "rwx" });
    fs.mount("/Cemu/shaderCache", caches.shaderCache, { mode: "rwx" });
    fs.mount(`/android/data/guests/${PACKAGE}/files/datastore/appSettings.json`, encode(JSON.stringify({
        emulationSettings: { isMotionEnabled: true, isPadVisible: false },
        storageSettings: { dataRootPath: fs.path("/Cemu") },
    })), { mode: "rw" });
    for (const [name, bytes] of Object.entries(args.configuration.render())) {
        fs.mount(`/Cemu/${name}`, bytes, { mode: "rw" });
    }

    const discKeys: string[] = [];
    for (const key of await args.keyStore.list({ namespace: "content" })) {
        if (key.titleId !== undefined) continue;
        const bytes = await (await args.keyStore.open(key)).bytes();
        if (bytes.length !== 16) throw new Error(`Invalid Wii U disc key ${key.id}`);
        discKeys.push(`${Array.from(bytes, byte => byte.toString(16).padStart(2, "0")).join("")}\n`);
    }
    fs.mount("/Cemu/keys.txt", encode(discKeys.join("")), { mode: "r" });

    if (args.storage.mlc) fs.mount("/Cemu/mlc01", args.storage.mlc, { mode: "rwx" });
    const escape = (text: string) => text.replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);
    const titles = args.addons
        .filter(addon => "installed" in addon)
        .filter(addon => args.storage.mlc && addon.installed.device === "mlc")
        .map(addon => `<title titleId="${escape(addon.id)}"><format>1</format><path>${escape(fs.path(`/Cemu/mlc01/${addon.installed.path}`))}</path></title>`);
    fs.mount("/Cemu/title_list_cache.xml", encode(`<?xml version="1.0" encoding="UTF-8"?>\n<title_list>${titles.join("")}</title_list>\n`), { mode: "rw" });

    fs.mount("/Cemu/cafeLibs/swkbd.rpl", SWKBD_RPL, { mode: "r" });
    fs.mount(`${SWKBD}/swkbd.pack`, new Uint8Array(), { mode: "r" });
    fs.mount(`${SWKBD}/polymer`, new Channel(async (request) => {
        const header = new DataView(request.buffer, request.byteOffset, request.byteLength);
        const maxLength = header.getUint32(0);
        const initialLength = header.getUint32(4);
        const hintLength = header.getUint32(8);
        const decode = (offset: number, length: number) => String.fromCharCode(
            ...Array.from({ length }, (_, index) => header.getUint16(12 + (offset + index) * 2)));
        const reply = await args.prompt({
            kind: "keyboard",
            title: "",
            text: decode(initialLength, hintLength),
            initialText: decode(0, initialLength),
            maxLength,
            buttons: [{ label: "OK", role: "accept" }, { label: "Cancel", role: "reject" }],
        });
        const text = (reply.text ?? "").slice(0, maxLength);
        const answer = new DataView(new ArrayBuffer(8 + text.length * 2));
        answer.setUint32(0, reply.button === 0 ? 0 : 1);
        answer.setUint32(4, text.length);
        for (let index = 0; index < text.length; index++) answer.setUint16(8 + index * 2, text.charCodeAt(index));
        return new Uint8Array(answer.buffer);
    }), { mode: "rwx" });

    const game = fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });
    const channel = script = new Channel();
    const controllers = Object.fromEntries(args.controllerTopology.mappings.map(({ gamepad, target, layout }) =>
        [gamepad, { index: target.group === "gamepad" ? 0 : target.port + 1, layout }]));
    channel.request(encode(JSON.stringify({ controllers })))
        .catch(error => console.error(`polymer watermelonu: controllers were not assigned: ${error}`));

    return {
        command: fs.path("/WatermelonU.apk"),
        intent: {
            activity: "info.cemu.cemu.emulation.EmulationActivity",
            extras: { [`${PACKAGE}.LaunchPath`]: game },
        },
        hooks: { graphics: ["vulkan"], input: [], scripts: [{ script: android, input: androidInput, channel }] },
        surfaces: [{ index: 0, resolution: [1280, 720] }, { index: 1, resolution: [854, 480] }],
    };
};

export const onPauseResume = async ({ pauseState }: PauseResumeContext) => {
    await script?.request(new TextEncoder().encode(JSON.stringify({ paused: pauseState === "pause" })));
};

export function onSaveCheckpoint({ storage, save, changed }: SaveCheckpointContext) {
    if (storage !== "mlc") return true;
    const user = `${save.path}/user/`;
    const committed = `${save.path}/meta/saveinfo.xml`;
    return !changed.some((entry) => entry.path.startsWith(user))
        || changed.some((entry) => entry.path === committed);
}

export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch, onPauseResume, onSaveCheckpoint };
