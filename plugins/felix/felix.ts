import { runtimeUpdates } from "polymer:updates";
import { caches, config } from "polymer:plugin";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { osIdentifier } from "polymer:sys";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@^0.1.0";
import type { EmulatorLaunchArgs } from "polymer:api";

const runtime = new EmulatorUpdates({
    name: "Felix",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "stable"),
    connect,
    download,
    unarchive,
    Job,
});

export const onPluginLoad = () => runtime.ready();

export const { onCheckUpdates, onFetchUpdate } = runtimeUpdates(runtime, "felix");

export const onLaunch = async (args: EmulatorLaunchArgs) => {
    const fs = args.filesystem;
    fs.mount("/Felix", await runtime.launch(), { mode: "rx" });
    fs.mount("/User");
    fs.mount("/User/AppData/Local/Felix");
    const game = fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });

    return {
        command: fs.path("/Felix/Felix.exe"),
        workingDirectory: fs.path("/Felix"),
        argv: [game],
        env: [["USERPROFILE", fs.path("/User")], ["APPDATA", fs.path("/User/AppData/Roaming")],
            ["LOCALAPPDATA", fs.path("/User/AppData/Local")], ["TEMP", fs.path("/User/Temp")],
            ["TMP", fs.path("/User/Temp")]],
        isolate: true,
        hooks: { graphics: ["d3d11"], input: ["xinput"] },
        surfaces: [{ index: 0, pattern: "Felix" }],
    };
};

export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onLaunch };
