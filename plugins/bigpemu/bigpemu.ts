import { runtimeUpdates } from "polymer:updates";
import { caches, config } from "polymer:plugin";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { osIdentifier } from "polymer:sys";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@^0.1.0";
import type { ConfigurationResult, EmulatorLaunchArgs, Package, UserConfiguration } from "polymer:api";

const runtime = new EmulatorUpdates({
    name: "BigPEmu",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "stable"),
    connect,
    download,
    unarchive,
    Job,
});

export const onPluginLoad = () => runtime.ready();

export const { onCheckUpdates, onFetchUpdate } = runtimeUpdates(runtime, "bigpemu");

export const onConfigure = (_pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
    schema: "bigpemu/v1",
    groups: [{
        key: "graphics",
        title: "Graphics",
        options: [{
            key: "vsync",
            title: "VSync",
            description: "Synchronize frames to the display's refresh rate to prevent tearing.",
            type: "bool",
            default: true,
        }],
    }],
    values: { graphics: { vsync: userConfiguration?.graphics?.vsync !== false } },
});

export const onLaunch = async (args: EmulatorLaunchArgs) => {
    const fs = args.filesystem;
    fs.mount("/BigPEmu", await runtime.launch(), { mode: "rx" });
    fs.mount("/User");
    const game = fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });
    const settings = {
        BigPEmuConfig: {
            VideoPlugin: "BigPEmu_Video_OpenGL",
            InputPlugin: "BigPEmu_Various_SDL2",
            Video: { DisplayMode: 0, VSync: args.userConfiguration?.graphics?.vsync === false ? 0 : 1 },
            Input: { AutoAssign: 1 },
        },
    };
    fs.mount("/User/AppData/Roaming/BigPEmu/BigPEmuConfig.bigpcfg",
        new TextEncoder().encode(JSON.stringify(settings, null, 4)), { mode: "rw" });

    return {
        command: fs.path("/BigPEmu/BigPEmu.exe"),
        workingDirectory: fs.path("/BigPEmu"),
        argv: [game],
        env: [["USERPROFILE", fs.path("/User")], ["APPDATA", fs.path("/User/AppData/Roaming")],
            ["LOCALAPPDATA", fs.path("/User/AppData/Local")], ["TEMP", fs.path("/User/Temp")],
            ["TMP", fs.path("/User/Temp")], ["SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "1"]],
        isolate: true,
        hooks: { graphics: ["opengl"], input: ["sdl2"] },
        surfaces: [{ index: 0, pattern: "BigPEmu" }],
    };
};

export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch };
