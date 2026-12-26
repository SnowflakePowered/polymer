import { runtimeUpdates } from "polymer:updates";
import { caches, config } from "polymer:plugin";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { graphicsApis, osIdentifier } from "polymer:sys";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@^0.1.0";
import type { ConfigurationResult, DirectoryResource, EmulatorLaunchArgs, FileEntry, GraphicsHook, Package, Storage, UserConfiguration } from "polymer:api";

const isMacos = osIdentifier.startsWith("macos-");
const isLinux = osIdentifier.startsWith("linux-");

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

export const { onCheckUpdates, onFetchUpdate } = runtimeUpdates(runtime, "vita3k");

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
    let vita3k: DirectoryResource | FileEntry = await runtime.launch();
    for await (const entry of vita3k) {
        if (isMacos && entry.kind === "directory" && entry.name === "Vita3K.app") vita3k = entry;
        if (isLinux && entry.kind === "file" && /\.appimage$/i.test(entry.name)) vita3k = entry;
    }
    fs.mount(isMacos ? "/Vita3K.app" : "/Vita3K", vita3k, { mode: "rx" });
    const portable = isMacos ? "/portable" : isLinux ? "/Vita3K/usr/bin/portable" : "/Vita3K/portable";
    fs.mount(portable);
    fs.mount(`${portable}/fs`, args.storage.emmc, { mode: "rwx" });
    for (const device of ["host0", "grw0", "imc0", "sd0", "uma0", "xmc0"]) fs.mount(`${portable}/fs/${device}`);
    fs.mount(`${portable}/cache`, caches.cache, { mode: "rwx" });
    fs.mount("/User");
    if (!isMacos && !isLinux) {
        fs.mount("/User/Temp");
        fs.mount("/User/AppData/Roaming");
        fs.mount("/User/AppData/Local");
    }
    const titleId = installed.path.split("/").filter(Boolean).at(-1)!;
    const api = graphicsApi(args.userConfiguration);
    args.configuration.options().config["backend-renderer"] = api.value;
    for (const [name, bytes] of Object.entries(args.configuration.render())) {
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
        surfaces: [{ index: 0, pattern: `\\(${titleId}\\)$` }],
    };
};

export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch };
