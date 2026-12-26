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
    name: "Atari800",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "stable"),
    connect,
    download,
    unarchive,
    Job,
});

export const onPluginLoad = () => runtime.ready();

export const { onCheckUpdates, onFetchUpdate } = runtimeUpdates(runtime, "atari800");

export const onConfigure = (_pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
    schema: "atari800/v1",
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
    fs.mount("/Atari800", await runtime.launch(), { mode: "rx" });
    fs.mount("/User");
    const game = fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });
    const cartType = CART_TYPES[args.launchSet[0].package.length ?? 0];
    const bios = (await args.firmwareStore.list()).find(file => file.byteLength === 2048);
    const firmware = bios ? ["-5200_rom", fs.mount("/User/5200.rom", await args.firmwareStore.open(bios.label), { mode: "r" })]
        : ["-5200-rev", "altirra"];
    const header = new TextEncoder().encode("Atari 800 Emulator, Version 7.3.1\n");
    const settings = args.configuration.render()["atari800.cfg"];
    fs.mount("/User/atari800.cfg", new Uint8Array([...header, ...settings]), { mode: "rw" });

    return {
        command: fs.path("/Atari800/atari800.exe"),
        workingDirectory: fs.path("/Atari800"),
        argv: ["-config", fs.path("/User/atari800.cfg"), "-no-autosave-config", "-5200", ...firmware,
            "-video-accel", args.userConfiguration?.graphics?.vsync === true ? "-vsync" : "-no-vsync", "-windowed",
            ...(cartType === undefined ? [] : ["-cart-type", String(cartType)]), "-cart", game],
        env: [["HOME", fs.path("/User")], ["USERPROFILE", fs.path("/User")], ["APPDATA", fs.path("/User/AppData/Roaming")],
            ["LOCALAPPDATA", fs.path("/User/AppData/Local")], ["TEMP", fs.path("/User/Temp")],
            ["TMP", fs.path("/User/Temp")], ["SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "1"]],
        isolate: true,
        hooks: { graphics: ["opengl"], input: ["sdl2"] },
        surfaces: [{ index: 0, pattern: "Atari 800" }],
    };
};

export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch };
