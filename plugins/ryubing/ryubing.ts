import { caches } from "polymer:plugin";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { osIdentifier } from "polymer:sys";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@0.1.1";
import type { ConfigurationResult, EmulatorLaunchArgs, Package, UserConfiguration } from "polymer:api";

const runtime = new EmulatorUpdates({
    name: "Ryubing", cache: caches.runtime, osIdentifier, channel: "stable", connect, download, unarchive, Job,
});

export const onPluginLoad = () => runtime.ready();
export const { onCheckUpdates, onFetchUpdate } = runtime.callbacks("ryubing");

function settings(configuration?: UserConfiguration) {
    const scale = configuration?.graphics?.resolution;
    return {
        system: { docked: configuration?.system?.docked !== false },
        graphics: { resolution: typeof scale === "number" && Number.isInteger(scale) && scale >= 1 && scale <= 4 ? scale : 1 },
    };
}

export const onConfigure = (_pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
    schema: "ryubing/v1",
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
    graphics: { resolution: number },
    system: { docked: boolean },
}>) {
    const fs = args.filesystem;
    if (!args.storage.emmc) throw new Error("Select Switch internal storage and a save repository.");
    fs.mount("/Ryubing", await runtime.launch(), { mode: "rx" });
    fs.mount("/Ryubing/portable");
    fs.mount("/Ryubing/portable/bis", args.storage.emmc, { mode: "rwx" });
    fs.mount("/Ryubing/portable/system");
    for (const dir of ["/User", "/User/Temp", "/User/AppData/Roaming", "/User/AppData/Local"]) fs.mount(dir);
    fs.mount("/Ryubing/portable/Logs", caches.logs, { mode: "rwx" });
    const encoder = new TextEncoder();
    for (const namespace of ["system", "content"] as const) {
        const lines: string[] = [];
        for (const key of await args.keyStore.list({ namespace })) {
            if (!/^[a-z0-9_]+$/i.test(key.id)) continue;
            const bytes = await (await args.keyStore.open(key)).bytes();
            lines.push(key.id + " = " + Array.from(bytes, b => b.toString(16).padStart(2, "0")).join(""));
        }
        if (namespace === "system" && !lines.length) throw new Error("Import prod.keys before launching Ryubing.");
        const file = namespace === "system" ? "prod.keys" : "title.keys";
        fs.mount("/Ryubing/portable/system/" + file, encoder.encode(lines.join("\n") + "\n"), { mode: "r" });
    }
    for (const mod of args.mods) if (mod.format === "nsw.layeredfs") fs.mount("/Ryubing/portable/mods/contents/" + mod.title.toLowerCase() + "/Polymer", mod.root, { mode: "rx" });
    const pkg = args.launchSet[0].package;
    const homebrew = /\.nro$/i.test(pkg.filename);
    if (homebrew && (pkg.length ?? 0) > 256 * 1024 * 1024) {
        throw new Error("Homebrew exceeds the in-memory launch limit");
    }
    const game = homebrew
        ? fs.mount("/Game/homebrew.nro", await pkg.binary.bytes(), { mode: "rw" })
        : fs.mount("/Game", pkg, { mode: "rx" });
    const files = new Map<string, string>();
    const dlc = new Map<string, string[]>();
    let update: string | undefined;
    for (const addon of args.addons) {
        if (!("file" in addon)) continue;
        let path = addon.bundled ? game : files.get(addon.digest);
        if (!path) {
            path = fs.mount("/Addons/" + addon.digest + "." + addon.extension, addon.file, { mode: "r" });
            files.set(addon.digest, path);
        }
        if (addon.depotType === "appupdate") {
            update = path;
        } else {
            if (!addon.member || !/^[a-f0-9]{16}$/i.test(addon.id)) throw new Error("Invalid Switch DLC metadata");
            const entries = dlc.get(path) ?? [];
            entries.push(`{"path":${JSON.stringify(addon.member)},"title_id":${BigInt("0x" + addon.id)},"is_enabled":true}`);
            dlc.set(path, entries);
        }
    }
    if (update || dlc.size) {
        const title = pkg.titleId?.toLowerCase();
        if (!title || !/^[a-f0-9]{16}$/.test(title)) throw new Error("Missing Switch application ID");
        const root = "/Ryubing/portable/games/" + title;
        if (update) {
            fs.mount(root + "/updates.json", encoder.encode(JSON.stringify({ selected: update, paths: [update] })), { mode: "rw" });
        }
        if (dlc.size) {
            const entries = Array.from(dlc, ([path, items]) =>
                `{"path":${JSON.stringify(path)},"dlc_nca_list":[${items.join(",")}]}`);
            fs.mount(root + "/dlc.json", encoder.encode("[" + entries.join(",") + "]"), { mode: "rw" });
        }
    }
    const options = args.configuration.options();
    const { system, graphics } = settings(args.userConfiguration);
    options.system.docked = system.docked;
    options.graphics.resolution = graphics.resolution;
    const rendered = new TextDecoder().decode(args.configuration.render()["arguments.ini"]);
    const argv = ["--no-gui"];
    for (const line of rendered.trim().split(/\r?\n/)) {
        const [key, value] = line.split("=");
        if (key === "disable-docked-mode") {
            if (value === "true") argv.push("--disable-docked-mode");
        } else if (key === "input-id-1") {
            const device = value.toLowerCase().replace(/^(..)(..)....(..)(..)(....)(....)(.*)$/, "0-0000$2$1-$4$3-$5-$6-$7");
            argv.push("--input-id-1", device);
        } else {
            argv.push("--" + key, value);
        }
    }
    argv.push(game);
    return {
        command: fs.path("/Ryubing/Ryujinx.exe"),
        workingDirectory: fs.path("/Ryubing"),
        argv,
        env: [["SDL3_DYNAMIC_API", fs.path("/Ryubing/SDL3.dll")], ["USERPROFILE", fs.path("/User")], ["APPDATA", fs.path("/User/AppData/Roaming")],
            ["LOCALAPPDATA", fs.path("/User/AppData/Local")], ["TEMP", fs.path("/User/Temp")], ["TMP", fs.path("/User/Temp")]],
        isolate: true,
        hooks: { graphics: ["vulkan"], input: ["sdl3"] },
        surfaces: [{ index: 0, resolution: [1280, 720] }],
    };
}

export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch };
