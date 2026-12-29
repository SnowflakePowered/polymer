import { caches, config, installed as installedApp } from "polymer:plugin";
import { Channel } from "polymer:channel";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { graphicsApis, osIdentifier } from "polymer:sys";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@0.1.2";
import type { ConfigurationResult, DirectoryResource, EmulatorLaunchArgs, FileEntry, GraphicsHook, Package, PauseResumeContext, Storage, UserConfiguration } from "polymer:api";
import { android } from "pkg:hooks/android/android.ts";
import androidInput from "pkg:hooks/android/input.toml";
import { IME_SUPRX } from "pkg:ime.ts";

const isMacos = osIdentifier.startsWith("macos-");
const isLinux = osIdentifier.startsWith("linux-");
const isAndroid = osIdentifier.startsWith("android-");
const DEVICES = ["host0", "grw0", "imc0", "sd0", "uma0", "xmc0"];

let script: Channel | null = null;

const runtime = new EmulatorUpdates({
    name: "Vita3K",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "nightly"),
    connect,
    download,
    unarchive,
    Job,
});

export const onPluginLoad = () => runtime.ready();

const updates = runtime.callbacks("vita3k");

export const onCheckUpdates: typeof updates.onCheckUpdates = async function* (query) {
    if (!installedApp) yield* updates.onCheckUpdates(query);
};

export const onFetchUpdate = updates.onFetchUpdate;

const GRAPHICS_APIS = ([
    { hook: "vulkan", label: "Vulkan", value: "Vulkan" },
    { hook: "opengl", label: "OpenGL", value: "OpenGL" },
] satisfies { hook: GraphicsHook, label: string, value: string }[]).filter(api => graphicsApis.includes(api.hook));

function graphicsApi(configuration?: UserConfiguration) {
    return GRAPHICS_APIS.find(api => api.hook === configuration?.graphics?.api) ?? GRAPHICS_APIS[0];
}

export const onConfigure = (_pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
    schema: "vita3k/v1",
    groups: GRAPHICS_APIS.length > 1 ? [{
        key: "graphics",
        title: "Graphics",
        options: [{
            key: "api",
            title: "Graphics API",
            type: "select",
            default: GRAPHICS_APIS[0].hook,
            choices: GRAPHICS_APIS.map(api => ({ key: api.hook, label: api.label })),
        }],
    }] : [],
    values: GRAPHICS_APIS.length > 1 ? { graphics: { api: graphicsApi(userConfiguration)?.hook ?? null } } : {},
});

function mountKeyboard(args: EmulatorLaunchArgs, vita: string, titleId: string) {
    const fs = args.filesystem;
    fs.mount(`${vita}/ux0/tai/polymer.suprx`, IME_SUPRX, { mode: "r" });
    fs.mount(`${vita}/ux0/tai/config.txt`, new TextEncoder().encode(`*${titleId}\nux0:tai/polymer.suprx\n`), { mode: "r" });
    fs.mount(`${vita}/host0/polymer`, new Channel(async (request) => {
        const header = new DataView(request.buffer, request.byteOffset, request.byteLength);
        const [maxLength, initialLength, titleLength, cancelable] = [0, 4, 8, 12].map(offset => header.getUint32(offset, true));
        const decode = (offset: number, length: number) => String.fromCharCode(
            ...Array.from({ length }, (_, index) => header.getUint16(16 + (offset + index) * 2, true)));
        const initialText = decode(0, initialLength);
        const reply = await args.prompt({
            kind: "keyboard",
            title: decode(initialLength, titleLength),
            text: "",
            initialText,
            maxLength,
            buttons: [{ label: "OK", role: "accept" }, ...cancelable ? [{ label: "Cancel", role: "reject" }] : []],
        });
        const accepted = reply.button === 0;
        const text = (accepted ? reply.text ?? "" : initialText).slice(0, maxLength);
        const answer = new DataView(new ArrayBuffer(8 + text.length * 2));
        answer.setUint32(0, accepted || !cancelable ? 0 : 1, true);
        answer.setUint32(4, text.length, true);
        for (let index = 0; index < text.length; index++) answer.setUint16(8 + index * 2, text.charCodeAt(index), true);
        return new Uint8Array(answer.buffer);
    }), { mode: "rwx" });
}

export const onLaunch = async (args: EmulatorLaunchArgs<{
    config: { "backend-renderer": string },
}, Readonly<{ emmc?: Storage }>>) => {
    if (!args.storage.emmc) {
        throw new Error("Select a PlayStation Vita NAND and save repository for internal storage, and install system software before launching Vita3K.");
    }
    const installed = args.launchSet[0].package.installed;
    if (!installed) {
        throw new Error("Install the PlayStation Vita title before launching it in Vita3K.");
    }
    const fs = args.filesystem;
    const titleId = installed.path.split("/").filter(Boolean).at(-1)!;
    const api = graphicsApi(args.userConfiguration);
    args.configuration.options().config["backend-renderer"] = api.value;
    const { "overlay_settings.xml": overlay, ...files } = args.configuration.render();
    if (isAndroid) {
        let apk: DirectoryResource | FileEntry = installedApp?.apk ?? await runtime.launch();
        if (apk.kind === "directory") {
            for await (const entry of apk) {
                if (entry.kind === "file" && /\.apk$/i.test(entry.name)) apk = entry;
            }
        }
        const data = "/android/external/files/vita3k";
        fs.mount("/Vita3K.apk", apk, { mode: "rx" });
        fs.mount("/android");
        fs.mount("/android/data/shared_prefs/overlay_settings.xml", overlay, { mode: "rw" });
        fs.mount(`${data}/vita`, args.storage.emmc, { mode: "rwx" });
        for (const device of DEVICES) fs.mount(`${data}/vita/${device}`);
        mountKeyboard(args, `${data}/vita`, titleId);
        fs.mount(`${data}/cache`, caches.cache, { mode: "rwx" });
        for (const [name, bytes] of Object.entries(files)) fs.mount(`${data}/${name}`, bytes, { mode: "rw" });
        script = new Channel();
        return {
            command: fs.path("/Vita3K.apk"),
            intent: { activity: "org.vita3k.emulator.Emulator", extras: { title_id: titleId } },
            hooks: { graphics: [api.hook], input: [], scripts: [{ script: android, input: androidInput, channel: script }] },
            surfaces: [{ index: 0, resolution: [960, 544] }],
        };
    }
    let vita3k: DirectoryResource | FileEntry = await runtime.launch();
    for await (const entry of vita3k) {
        if (isMacos && entry.kind === "directory" && entry.name === "Vita3K.app") vita3k = entry;
        if (isLinux && entry.kind === "file" && /\.appimage$/i.test(entry.name)) vita3k = entry;
    }
    fs.mount(isMacos ? "/Vita3K.app" : "/Vita3K", vita3k, { mode: "rx" });
    const portable = isMacos ? "/portable" : isLinux ? "/Vita3K/usr/bin/portable" : "/Vita3K/portable";
    fs.mount(portable);
    fs.mount(`${portable}/fs`, args.storage.emmc, { mode: "rwx" });
    for (const device of DEVICES) fs.mount(`${portable}/fs/${device}`);
    mountKeyboard(args, `${portable}/fs`, titleId);
    fs.mount(`${portable}/cache`, caches.cache, { mode: "rwx" });
    fs.mount("/User");
    if (!isMacos && !isLinux) {
        fs.mount("/User/Temp");
        fs.mount("/User/AppData/Roaming");
        fs.mount("/User/AppData/Local");
    }
    for (const [name, bytes] of Object.entries(files)) {
        fs.mount(`${portable}/${name}`, bytes, { mode: "rw" });
    }
    return {
        command: fs.path(isMacos ? "/Vita3K.app/Contents/MacOS/Vita3K" : isLinux ? "/Vita3K/usr/bin/Vita3K" : "/Vita3K/Vita3K.exe"),
        workingDirectory: fs.path(isMacos ? "/Vita3K.app/Contents/MacOS" : isLinux ? "/Vita3K/usr/bin" : "/Vita3K"),
        argv: ["--frontend", "sdl", "-r", titleId],
        env: isMacos || isLinux ? [["HOME", fs.path("/User")]] : [["USERPROFILE", fs.path("/User")], ["APPDATA", fs.path("/User/AppData/Roaming")],
            ["LOCALAPPDATA", fs.path("/User/AppData/Local")], ["TEMP", fs.path("/User/Temp")], ["TMP", fs.path("/User/Temp")]],
        isolate: false,
        hooks: { graphics: [api.hook], input: ["sdl3"] },
        surfaces: [{ index: 0, resolution: [960, 544], pattern: `\\(${titleId}\\)$` }],
    };
};

export const onPauseResume = isAndroid ? async ({ pauseState }: PauseResumeContext) => {
    const reply = await script!.request(new TextEncoder().encode(JSON.stringify({ paused: pauseState === "pause" })));
    if (reply[0] !== 1) throw new Error(`Vita3K could not ${pauseState} the game`);
} : undefined;

export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch, onPauseResume };
