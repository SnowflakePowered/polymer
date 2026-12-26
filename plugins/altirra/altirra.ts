import { runtimeUpdates } from "polymer:updates";
import { caches, config } from "polymer:plugin";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { osIdentifier } from "polymer:sys";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@^0.1.0";
import type { ConfigurationResult, EmulatorLaunchArgs, Package, UserConfiguration } from "polymer:api";

const CART_TYPES: Record<number, number> = {
    0x1000: 20, 0x2000: 19, 0x4000: 6, 0x8000: 4, 0xA000: 7, 0x10000: 71, 0x20000: 72, 0x40000: 73, 0x80000: 74,
};

const runtime = new EmulatorUpdates({
    name: "Altirra",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "stable"),
    connect,
    download,
    unarchive,
    Job,
});

export const onPluginLoad = () => runtime.ready();

export const { onCheckUpdates, onFetchUpdate } = runtimeUpdates(runtime, "altirra");

export const onConfigure = (_pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
    schema: "altirra/v1",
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

export const onLaunch = async (args: EmulatorLaunchArgs) => {
    const fs = args.filesystem;
    fs.mount("/Altirra", await runtime.launch(), { mode: "rx" });
    fs.mount("/User");
    const game = fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });
    const cartType = CART_TYPES[args.launchSet[0].package.length ?? 0];

    return {
        command: fs.path("/Altirra/Altirra64.exe"),
        workingDirectory: fs.path("/Altirra"),
        argv: [`/portablealt:${fs.path("/User/Altirra.ini")}`, "/skipsetup", "/nosi", "/defprofile:5200", "/d3d11", "/w",
            args.userConfiguration?.graphics?.vsync === true ? "/vsync" : "/novsync", ...(cartType === undefined ? [] : ["/cartmapper", String(cartType)]), "/cart", game],
        env: [["USERPROFILE", fs.path("/User")], ["APPDATA", fs.path("/User/AppData/Roaming")],
            ["LOCALAPPDATA", fs.path("/User/AppData/Local")], ["TEMP", fs.path("/User/Temp")],
            ["TMP", fs.path("/User/Temp")]],
        isolate: true,
        hooks: { graphics: ["d3d11"], input: ["xinput"] },
        surfaces: [{ index: 0, pattern: "Altirra" }],
    };
};

export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch };
