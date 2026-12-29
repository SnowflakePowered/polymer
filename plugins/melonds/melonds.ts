import type {
    Actions, BatteryStorage, ConfigurationResult, DirectoryResource, EmulatorLaunchArgs, FileEntry, Package, ParsedHotkey,
    StateContext, UserConfiguration,
} from "polymer:api";
import { caches, config } from "polymer:plugin";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import { Job } from "polymer:jobs";
import { osIdentifier } from "polymer:sys";
import { unarchive } from "polymer:unarchive";
import { EmulatorUpdates } from "jsr:@polymer-fe/emulator-updates@0.1.1";
import { Channel } from "polymer:channel";
import { shift } from "pkg:hooks/shift.ts";
import { actions as actionHooks } from "pkg:hooks/actions.ts";

class StateSlots {
    static shift: Channel | null = null;
    static script: Channel | null = null;

    static async save(actions: Actions, directory: DirectoryResource, slot: number): Promise<FileEntry> {
        const shift = StateSlots.shift;
        if (!shift) throw new Error("melonDS's Shift hook script is not attached");
        await StateSlots.remove(directory, slot);
        if (await StateSlots.run("save", slot)) return await StateSlots.await(directory, slot);
        await shift.request(new Uint8Array([1]));
        try {
            StateSlots.activate(actions, "save", slot);
            return await StateSlots.await(directory, slot);
        } finally {
            await shift.request(new Uint8Array([0]));
        }
    }

    static native(slot: number): number {
        if (!Number.isInteger(slot) || slot < 0 || slot >= 8) {
            throw new RangeError(`melonDS save-state slot ${slot} is outside the supported range`);
        }
        return slot + 1;
    }

    /** Runs a slot's menu action through the hook script; false when the script left it to the hotkey. */
    static async run(operation: "load" | "save", slot: number): Promise<boolean> {
        const request = new TextEncoder().encode(JSON.stringify({ action: `${operation}_state_${slot}` }));
        return !!StateSlots.script && (await StateSlots.script.request(request))[0] !== 0;
    }

    static activate(actions: Actions, operation: "load" | "save", slot: number): void {
        const name = `${operation}_state_${slot}`;
        const action = actions[name];
        if (!action) throw new Error(`melonDS action '${name}' is unavailable`);
        action.activate();
    }

    static async remove(directory: DirectoryResource, slot: number): Promise<void> {
        for await (const entry of directory) {
            if (entry.kind === "file" && entry.name.toLowerCase().endsWith(`.ml${slot}`)) {
                await directory.remove(entry.name);
            }
        }
    }

    static async await(directory: DirectoryResource, slot: number): Promise<FileEntry> {
        const deadline = Date.now() + 25_000;
        do {
            for await (const entry of directory) {
                if (entry.kind === "file" && entry.name.toLowerCase().endsWith(`.ml${slot}`)) return entry;
            }
            await new Promise(resolve => setTimeout(resolve, 50));
        } while (Date.now() < deadline);
        throw new Error(`melonDS did not create save-state slot ${slot}`);
    }
}

const isLinux = osIdentifier.startsWith("linux-");

const runtime = new EmulatorUpdates({
    name: "melonDS",
    cache: caches.runtime,
    osIdentifier,
    channel: String(config.channel ?? "stable"),
    connect,
    download,
    unarchive,
    Job,
});

export const onPluginLoad = () => runtime.ready();

export const { onCheckUpdates, onFetchUpdate } = runtime.callbacks("melonds");

export const onConfigure = (_pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
    schema: "melonds/v1",
    groups: [{
        key: "graphics",
        title: "Graphics",
        options: [{
            key: "resolution",
            title: "Internal Resolution",
            description: "Multiple of the console's native resolution.",
            type: "int",
            default: 1,
            min: 1,
            max: MAX_RESOLUTION,
            choices: Array.from({ length: MAX_RESOLUTION }, (_, index) => ({ key: String(index + 1), label: `${256 * (index + 1)}×${192 * (index + 1)}` })),
        }, {
            key: "vsync",
            title: "VSync",
            description: "Synchronize frames to the display's refresh rate to prevent tearing.",
            type: "bool",
            default: true,
        }, {
            key: "frameLimit",
            title: "Frame Limiter",
            description: "Percentage of the console's native speed.",
            type: "int",
            default: 100,
            min: 50,
            max: 150,
        }],
    }],
    values: {
        graphics: {
            resolution: internalResolution(userConfiguration),
            vsync: userConfiguration?.graphics?.vsync !== false,
            frameLimit: frameLimit(userConfiguration),
        },
    },
});

const MAX_RESOLUTION = 8;

function internalResolution(configuration?: UserConfiguration): number {
    const value = configuration?.graphics?.resolution;
    return typeof value === "number" && Number.isInteger(value) ? Math.min(MAX_RESOLUTION, Math.max(1, value)) : 1;
}

function frameLimit(configuration?: UserConfiguration): number {
    const value = configuration?.graphics?.frameLimit;
    return typeof value === "number" && Number.isInteger(value) ? Math.min(150, Math.max(50, value)) : 100;
}

export const onLaunch = async (args: EmulatorLaunchArgs<{
    runtime: { TargetFPS: number },
    screen: { VSync: boolean },
    gl: { ScaleFactor: number },
    instance: { SaveFilePath: string, SavestatePath: string },
}, BatteryStorage>) => {
    const fs = args.filesystem;
    let melonDS: DirectoryResource | FileEntry = await runtime.launch();
    for await (const entry of melonDS) {
        if (isLinux && entry.kind === "file" && /\.appimage$/i.test(entry.name)) melonDS = entry;
    }
    const appDirectory = isLinux ? "/melonDS/usr/bin" : "/melonDS";
    fs.mount("/melonDS", melonDS, { mode: "rx" });
    fs.mount(`${appDirectory}/portable`);
    fs.mount("/User");
    fs.mount("/User/states", args.saveStates.directory, { mode: "rwx" });
    const game = fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });
    const filename = game.replaceAll("\\", "/").split("/").at(-1)!;
    const stem = filename.replace(/\.[^.]+$/, "");
    if (args.storage.battery) {
        fs.mount(`/User/saves/${stem}.sav`, args.storage.battery, { mode: "rw" });
    }
    const options = args.configuration.options();
    options.instance.SaveFilePath = fs.path("/User/saves");
    options.instance.SavestatePath = fs.path("/User/states");
    options.screen.VSync = args.userConfiguration?.graphics?.vsync !== false;
    options.gl.ScaleFactor = internalResolution(args.userConfiguration);
    options.runtime.TargetFPS = 60 * frameLimit(args.userConfiguration) / 100;
    for (const [name, bytes] of Object.entries(args.configuration.render())) {
        fs.mount(`${appDirectory}/portable/${name}`, bytes, { mode: "rw" });
    }
    StateSlots.shift = new Channel();
    StateSlots.script = isLinux ? null : new Channel();

    return {
        command: fs.path(isLinux ? `${appDirectory}/melonDS` : "/melonDS/melonDS.exe"),
        workingDirectory: fs.path(appDirectory),
        argv: ["--boot", "always", game],
        env: isLinux ? [["HOME", fs.path("/User")], ["XDG_CONFIG_HOME", fs.path("/User/.config")]]
            : [["USERPROFILE", fs.path("/User")], ["APPDATA", fs.path("/User/AppData/Roaming")],
                ["LOCALAPPDATA", fs.path("/User/AppData/Local")], ["TEMP", fs.path("/User/Temp")],
                ["TMP", fs.path("/User/Temp")]],
        isolate: true,
        hooks: {
            graphics: ["opengl"],
            input: ["sdl2"],
            scripts: [
                { script: shift, channel: StateSlots.shift },
                ...StateSlots.script ? [{ script: actionHooks, channel: StateSlots.script }] : [],
            ],
        },
        surfaces: [{ index: 0, resolution: [256, 384], pattern: isLinux ? undefined : "melonDS" }],
    };
};

export const onParseHotkey = (expression: string): ParsedHotkey => {
    const keys = expression.split("+");
    return { kind: "keyboard", code: keys.at(-1)!, modifiers: keys.slice(0, -1) };
};

export const onStateSave = async (context: StateContext) => {
    await StateSlots.save(context.actions, context.directory, StateSlots.native(context.slot));
};

export const onStateResume = async (context: StateContext) => {
    const slot = StateSlots.native(context.slot);
    if (!await StateSlots.run("load", slot)) StateSlots.activate(context.actions, "load", slot);
};

export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onConfigure, onLaunch, onParseHotkey, onStateSave, onStateResume };
