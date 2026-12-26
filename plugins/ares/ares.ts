import { runtimeUpdates } from "polymer:updates";
import { caches, config } from "polymer:plugin";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { osIdentifier } from "polymer:sys";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@^0.1.0";
import { systems } from "pkg:systems.ts";
import { AresBattery } from "pkg:battery.ts";
import aresRtc from "pkg:codecs/ares-rtc.ts";
import aresGbRtc from "pkg:codecs/ares-gb-rtc.ts";
import aresGbaRtc from "pkg:codecs/ares-gba-rtc.ts";
import type { BatteryStorage, ConfigurationResult, DirectoryResource, EmulatorLaunchArgs, FileEntry, Package, Storage, UserConfiguration } from "polymer:api";

type LaunchArgs = EmulatorLaunchArgs<{
    video: { driver: string, quality: string, blocking: boolean },
    input: { defocus: string, driver: string },
    general: { auto_save_memory: boolean, no_file_prompt: boolean, show_status_bar: boolean },
    paths: { home: string, saves: string, firmware: string, screenshots: string },
    [firmware: `${string}_firmware`]: Record<string, string>,
}, BatteryStorage & Readonly<{ card1?: Storage, pak1?: Storage, backup?: Storage }>>;

const isMacos = osIdentifier.startsWith("macos-");
const isLinux = osIdentifier.startsWith("linux-");

const runtime = new EmulatorUpdates({
    name: "ares",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "stable"),
    connect,
    download,
    unarchive,
    Job,
});

export const onPluginLoad = () => runtime.ready();

export const { onCheckUpdates, onFetchUpdate } = runtimeUpdates(runtime, "ares");

const N64_PLATFORMS = ["NINTENDO_N64", "NINTENDO_N64DD"];
const N64_RESOLUTIONS = [
    { key: "SD", label: "1x Native" },
    { key: "HD", label: "2x Native" },
    { key: "UHD", label: "4x Native" },
];

export const onConfigure = (pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
    schema: "ares/v1",
    groups: [{
        key: "graphics",
        title: "Graphics",
        options: [...(N64_PLATFORMS.includes(pkg.platform) ? [{
            key: "resolution",
            title: "Internal Resolution",
            type: "select",
            default: "SD",
            choices: N64_RESOLUTIONS,
        } as const] : []), {
            key: "vsync",
            title: "VSync",
            description: "Synchronize frames to the display's refresh rate to prevent tearing.",
            type: "bool",
            default: false,
        }],
    }],
    values: {
        graphics: {
            ...(N64_PLATFORMS.includes(pkg.platform) ? { resolution: n64Resolution(userConfiguration) } : {}),
            vsync: userConfiguration?.graphics?.vsync === true,
        },
    },
});

function n64Resolution(configuration?: UserConfiguration): string {
    const value = configuration?.graphics?.resolution;
    return N64_RESOLUTIONS.some(choice => choice.key === value) ? value as string : "SD";
}

export const onLaunch = async (args: LaunchArgs) => {
    const system = systems[args.console];
    if (!system) throw new Error(`ares does not support ${args.console}`);
    const fs = args.filesystem;
    let ares: DirectoryResource | FileEntry = await runtime.launch();
    for await (const entry of ares) {
        if (isMacos && entry.kind === "directory" && entry.name === "ares.app") ares = entry;
        if (isLinux && entry.kind === "file" && /\.appimage$/i.test(entry.name)) ares = entry;
    }
    fs.mount(isMacos ? "/ares.app" : "/ares", ares, { mode: "rx" });
    fs.mount("/User");
    fs.mount("/User/saves", caches.saves, { mode: "rw" });
    const game = fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });
    const filename = game.replaceAll("\\", "/").split("/").at(-1)!;
    const stem = filename.replace(/\.[^.]+$/, "");
    const battery = args.storage.battery && await AresBattery.suffix(args.console, args.launchSet[0].package);
    if (args.storage.battery && battery) {
        const folder = args.console === "NINTENDO_GBC" ? "Game Boy" : system.name;
        fs.mount(`/User/saves/${folder}/${stem}${battery}`, args.storage.battery, { mode: "rw" });
        const clock = ({ NINTENDO_GB: aresGbRtc, NINTENDO_GBC: aresGbRtc, NINTENDO_GBA: aresGbaRtc } as Record<string, typeof aresRtc>)[args.console] ?? aresRtc;
        fs.mount(`/User/saves/${folder}/${stem}.rtc`, args.storage.battery, { mode: "rw", format: clock });
    }
    if (args.console === "NINTENDO_N64" && args.storage.pak1) {
        fs.mount(`/User/saves/${system.name}/${stem}.pak`, args.storage.pak1, { mode: "rw" });
    }
    if (args.console === "SONY_PSX" && args.storage.card1) {
        fs.mount(`/User/saves/PlayStation/${stem}.card`, args.storage.card1, { mode: "rw" });
    }
    if (["SEGA_CD", "SEGA_32X_CD"].includes(args.console) && args.storage.backup) {
        const bram = args.console === "SEGA_CD" ? "Mega CD" : "Mega CD 32X";
        fs.mount(`/User/saves/${bram}/${bram}.bram`, args.storage.backup, { mode: "rw" });
    }

    const options = args.configuration.options();
    options.video.driver = isMacos ? "Metal" : "OpenGL 3.2";
    options.video.blocking = args.userConfiguration?.graphics?.vsync === true;
    if (N64_PLATFORMS.includes(args.console)) options.video.quality = n64Resolution(args.userConfiguration);
    options.input.defocus = "Allow";
    options.input.driver = "SDL";
    options.general.auto_save_memory = true;
    options.general.no_file_prompt = true;
    options.general.show_status_bar = false;
    // ares concatenates filenames onto these paths, so retain the trailing slash.
    options.paths.home = `${fs.path("/User/saves/Systems")}/`;
    options.paths.saves = `${fs.path("/User/saves")}/`;
    options.paths.firmware = `${fs.path("/User/firmware")}/`;
    options.paths.screenshots = `${fs.path("/User/screenshots")}/`;
    await AresFirmware.mount(args);
    fs.mount("/User/settings.bml", args.configuration.render()["settings.bml"], { mode: "rw" });
    return {
        command: fs.path(isMacos ? "/ares.app/Contents/MacOS/ares" : isLinux ? "/ares/bin/ares" : "/ares/ares.exe"),
        workingDirectory: fs.path(isMacos ? "/ares.app/Contents/MacOS" : "/ares"),
        argv: ["--kiosk", "--settings-file", fs.path("/User/settings.bml"), "--system", system.name, game],
        env: isMacos ? [] : isLinux ? [["HOME", fs.path("/User")], ["XDG_CONFIG_HOME", fs.path("/User/.config")]] : [["USERPROFILE", fs.path("/User")], ["APPDATA", fs.path("/User/AppData/Roaming")],
            ["LOCALAPPDATA", fs.path("/User/AppData/Local")], ["TEMP", fs.path("/User/Temp")],
            ["TMP", fs.path("/User/Temp")]],
        isolate: true,
        hooks: { graphics: [isMacos ? "metal" : "opengl"], input: ["sdl3"] },
        surfaces: [isMacos || isLinux ? { index: 0 } : { index: 0, pattern: "ares" }],
    };
};

class AresFirmware {
    static async mount(args: LaunchArgs): Promise<void> {
        const system = systems[args.console];
        if (system.firmware.length === 0) return;
        const files = await args.firmwareStore.list();
        const available = await Promise.all(files.map(async file => {
            const resource = await args.firmwareStore.open(file.label);
            return { resource, sha256: await resource.digest("sha2") };
        }));
        const options = args.configuration.options()[`${(system.firmwareSystem ?? system.name).replaceAll(/[ ()]/g, "").toLowerCase()}_firmware`];
        let mounted = 0;
        for (const [slot, hash] of system.firmware) {
            const file = hash ? available.find(file => file.sha256 === hash) : available[0];
            if (!file) continue;
            const name = `/User/firmware/${slot}.bin`;
            args.filesystem.mount(name, file.resource, { mode: "r" });
            options[slot.replaceAll(".", "_")] = args.filesystem.path(name);
            mounted++;
        }
        if (mounted === 0 && ["COLECO_CV", "NEC_TGCD", "NINTENDO_FDS", "NINTENDO_GBA", "NINTENDO_N64DD", "SEGA_32X_CD", "SEGA_CD", "SEGA_SAT", "SNK_NG", "SNK_NGP", "SNK_NGPC", "SONY_PSX"].includes(args.console)) {
            throw new Error(`ares requires a compatible ${system.name} BIOS. Import the firmware into Polymer first.`);
        }
    }
}

export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch };
