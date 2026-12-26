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
    name: "Stella",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "stable"),
    connect,
    download,
    unarchive,
    Job,
});

export const onPluginLoad = () => runtime.ready();

export const { onCheckUpdates, onFetchUpdate } = runtimeUpdates(runtime, "stella");

export const onConfigure = (_pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
    schema: "stella/v1",
    groups: [{
        key: "graphics",
        title: "Graphics",
        options: [{
            key: "vsync",
            title: "VSync",
            description: "Synchronize frames to the display's refresh rate to prevent tearing.",
            type: "bool",
            default: false,
        }],
    }],
    values: { graphics: { vsync: userConfiguration?.graphics?.vsync === true } },
});

export const onLaunch = async (args: EmulatorLaunchArgs<{ settings: { vsync: boolean } }>) => {
    const fs = args.filesystem;
    fs.mount("/Stella", await runtime.launch(), { mode: "rx" });
    fs.mount("/User");
    fs.mount("/User/Stella");
    const game = fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });
    args.configuration.options().settings.vsync = args.userConfiguration?.graphics?.vsync === true;
    fs.mount("/User/Stella/stella.sqlite3", args.configuration.render()["stella.sqlite3"], { mode: "rw" });

    return {
        command: fs.path("/Stella/Stella.exe"),
        workingDirectory: fs.path("/Stella"),
        argv: ["-basedir", fs.path("/User/Stella"), game],
        env: [["USERPROFILE", fs.path("/User")], ["APPDATA", fs.path("/User/AppData/Roaming")],
            ["LOCALAPPDATA", fs.path("/User/AppData/Local")], ["TEMP", fs.path("/User/Temp")],
            ["TMP", fs.path("/User/Temp")], ["SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "1"]],
        isolate: true,
        hooks: { graphics: ["opengl"], input: ["sdl2"] },
        surfaces: [{ index: 0, pattern: "Stella" }],
    };
};

export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch };
