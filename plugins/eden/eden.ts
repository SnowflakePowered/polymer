import { qtDialogs } from "jsr:@polymer-fe/qt-dialogs@^0.2.0";
import { caches } from "polymer:plugin";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { osIdentifier } from "polymer:sys";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@0.1.1";
import type { ConfigurationResult, EmulatorLaunchArgs, Package, UserConfiguration } from "polymer:api";

const runtime = new EmulatorUpdates({
    name: "Eden", cache: caches.runtime, osIdentifier, channel: "stable", connect, download, unarchive, Job,
});

export const onPluginLoad = () => runtime.ready();
export const { onCheckUpdates, onFetchUpdate } = runtime.callbacks("eden");

function settings(configuration?: UserConfiguration) {
    const scale = configuration?.graphics?.resolution;
    return {
        system: { docked: configuration?.system?.docked !== false },
        graphics: { resolution: typeof scale === "number" && Number.isInteger(scale) && scale >= 1 && scale <= 4 ? scale : 1 },
    };
}

export const onConfigure = (_pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
    schema: "eden/v1",
    groups: [{
        key: "system",
        title: "System",
        options: [{ key: "docked", title: "Docked Mode", type: "bool", default: true }],
    }, {
        key: "graphics",
        title: "Graphics",
        options: [{ key: "resolution", title: "Resolution Scale", type: "int", default: 1, min: 1, max: 4 }],
    }],
    values: settings(userConfiguration),
});

export async function onLaunch(args: EmulatorLaunchArgs<{
    renderer: { resolution: number },
    system: { docked: number },
    ui: { count: number, directory: string },
}>) {
    const fs = args.filesystem;
    if (!args.storage.emmc) throw new Error("Select Switch internal storage and a save repository.");
    fs.mount("/Eden", await runtime.launch(), { mode: "rx" });
    fs.mount("/Eden/user");
    const title = args.launchSet[0].package.titleId?.toUpperCase();
    if (!title || !/^[0-9A-F]{16}$/.test(title)) throw new Error("Missing Switch application ID");
    const profile = new Uint8Array(0x650);
    profile[0x18] = profile[0x28] = 1;
    profile.set(new TextEncoder().encode("Polymer"), 0x38);
    const account = "00000000000000010000000000000000";
    const device = "00000000000000000000000000000000";
    const base = "user/save/0000000000000000";
    const format = { directories: {
        [base + "/" + account + "/" + title]: "user/save/account/" + account + "/" + title,
        [base + "/" + device + "/" + title]: "user/save/device/" + title,
    } };
    fs.mount("/Eden/user/nand", args.storage.emmc, { mode: "rwx", format });
    fs.mount("/Eden/user/nand/system/save/8000000000000010/su/avators/profiles.dat", profile, { mode: "rw" });
    fs.mount("/Eden/user/nand/user/save/cache");
    for (const dir of ["config", "cache", "sdmc", "dump", "keys", "shader"]) fs.mount("/Eden/user/" + dir);
    for (const dir of ["/User", "/User/Temp", "/User/AppData/Roaming", "/User/AppData/Local"]) fs.mount(dir);
    fs.mount("/Eden/user/log", caches.logs, { mode: "rwx" });
    const encoder = new TextEncoder();
    for (const namespace of ["system", "content"] as const) {
        const lines: string[] = [];
        for (const key of await args.keyStore.list({ namespace })) {
            if (!/^[a-z0-9_]+$/i.test(key.id)) continue;
            const bytes = await (await args.keyStore.open(key)).bytes();
            lines.push(key.id + " = " + Array.from(bytes, b => b.toString(16).padStart(2, "0")).join(""));
        }
        if (namespace === "system" && !lines.length) throw new Error("Import prod.keys before launching Eden.");
        const file = namespace === "system" ? "prod.keys" : "title.keys";
        fs.mount("/Eden/user/keys/" + file, encoder.encode(lines.join("\n") + "\n"), { mode: "r" });
    }
    const archives = new Set<string>();
    for (const addon of args.addons) {
        if (!("file" in addon) || addon.bundled || archives.has(addon.digest)) continue;
        const selected = args.addons.filter(item => "file" in item && item.digest === addon.digest);
        if (selected.length !== addon.components) {
            throw new Error("Eden loads an entire add-on package. Select all of its components or use Ryubing.");
        }
        const extension = "." + addon.extension;
        fs.mount("/Addons/" + addon.digest + extension, addon.file, { mode: "r" });
        archives.add(addon.digest);
    }
    const game = fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });
    const external = archives.size > 0;
    const options = args.configuration.options();
    const { system, graphics } = settings(args.userConfiguration);
    options.system.docked = Number(system.docked);
    options.renderer.resolution = [3, 6, 7, 8][graphics.resolution - 1];
    if (external) {
        options.ui.count = 1;
        options.ui.directory = fs.path("/Addons").replaceAll("\\", "/");
    }
    const config = args.configuration.render({ ini: { quote: "strings" } })["config.ini"];
    fs.mount(external ? "/Eden/user/config/qt-config.ini" : "/Eden/user/config/sdl2-config.ini", config, { mode: "rw" });
    return {
        command: fs.path(external ? "/Eden/eden.exe" : "/Eden/eden-cli.exe"),
        workingDirectory: fs.path("/Eden"),
        argv: external ? ["-g", game] : [game],
        env: [["USERPROFILE", fs.path("/User")], ["APPDATA", fs.path("/User/AppData/Roaming")],
            ["LOCALAPPDATA", fs.path("/User/AppData/Local")], ["TEMP", fs.path("/User/Temp")], ["TMP", fs.path("/User/Temp")]],
        isolate: true,
        hooks: { graphics: ["vulkan"], input: ["sdl2"], scripts: external ? [qtDialogs] : [] },
        surfaces: [{ index: 0, resolution: [1280, 720] }],
    };
}

export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch };
