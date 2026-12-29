import { caches, installed, EmulatorNotInstalledError } from "polymer:plugin";
import { Channel } from "polymer:channel";
import { connect } from "polymer:database";
import type {
    BatteryStorage, ConfigurationResult, EmulatorLaunchArgs, FileEntry, Package, PauseResumeContext, PluginCacheDirectory, QuitContext, Resolution,
    StateContext, UpdateQuery, UserConfiguration,
} from "polymer:api";
import { android } from "pkg:hooks/android/android.ts";
import androidInput from "pkg:hooks/android/input.toml";
import { Cores, type Core, type CoreUpdate } from "pkg:cores.ts";
import { CORE_OPTIONS, GENERAL, Settings, type ConfigurationGroup, type Options } from "pkg:settings.ts";
import { SYSTEMS, type System } from "pkg:systems.ts";

const GAME_ID = 1;
const BOOT_DEADLINE_MS = 60_000;

let script: Channel | null = null;
let startup: Promise<void> | undefined;
let states = "";
/** States only load in the core that wrote them, so their names start with it. */
let core = "";

class Lemuroid {
    static async send(message: object): Promise<boolean> {
        if (!script) throw new Error("Lemuroid is not running");
        return (await script.request(new TextEncoder().encode(JSON.stringify(message))))[0] === 1;
    }

    static async resolution(): Promise<Resolution | undefined> {
        if (!script || startup) return undefined;
        const data = await script.request(new Uint8Array([0]));
        if (data.length !== 4) return undefined;
        const view = new DataView(data.buffer, data.byteOffset, data.byteLength);
        return [view.getUint16(0, true), view.getUint16(2, true)] as const;
    }

    static async start(message: object): Promise<void> {
        const deadline = Date.now() + BOOT_DEADLINE_MS;
        while (!await Lemuroid.send(message)) {
            if (Date.now() >= deadline) throw new Error("the game did not start");
            await new Promise(resolve => setTimeout(resolve, 100));
        }
    }

    static async save(name: string, directory: StateContext["directory"], header?: number[]): Promise<FileEntry> {
        if (!await Lemuroid.send({ save: `${states}/${name}`, header })) throw new Error(`Lemuroid did not write ${name}`);
        for await (const entry of directory) {
            if (entry.kind === "file" && entry.name === name) return entry;
        }
        throw new Error(`Lemuroid did not write ${name}`);
    }

    static async load(path: string): Promise<void> {
        if (!await Lemuroid.send({ load: path })) throw new Error(`Lemuroid did not load ${path}`);
    }
}

class Library {
    /** Lemuroid only opens games in its library, by their row. */
    static async add(fileName: string, fileUri: string, systemId: string): Promise<void> {
        const db = await connect(caches.data.open("databases/retrograde", { read: true, write: true, create: true }), { readOnly: false });
        try {
            await db.exec(`
                CREATE TABLE IF NOT EXISTS room_master_table (id INTEGER PRIMARY KEY, identity_hash TEXT);
                INSERT OR REPLACE INTO room_master_table (id, identity_hash) VALUES (42, 'adc077d04b235bef6587c8b439086570');
                CREATE TABLE IF NOT EXISTS games (id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, fileName TEXT NOT NULL, fileUri TEXT NOT NULL, title TEXT NOT NULL, systemId TEXT NOT NULL, developer TEXT, coverFrontUrl TEXT, lastIndexedAt INTEGER NOT NULL, lastPlayedAt INTEGER, isFavorite INTEGER NOT NULL);
                CREATE UNIQUE INDEX IF NOT EXISTS index_games_id ON games (id);
                CREATE UNIQUE INDEX IF NOT EXISTS index_games_fileUri ON games (fileUri);
                CREATE INDEX IF NOT EXISTS index_games_title ON games (title);
                CREATE INDEX IF NOT EXISTS index_games_systemId ON games (systemId);
                CREATE INDEX IF NOT EXISTS index_games_lastIndexedAt ON games (lastIndexedAt);
                CREATE INDEX IF NOT EXISTS index_games_lastPlayedAt ON games (lastPlayedAt);
                CREATE INDEX IF NOT EXISTS index_games_isFavorite ON games (isFavorite);
                CREATE TABLE IF NOT EXISTS datafiles (id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, gameId INTEGER NOT NULL, fileName TEXT NOT NULL, fileUri TEXT NOT NULL, lastIndexedAt INTEGER NOT NULL, path TEXT, FOREIGN KEY(gameId) REFERENCES games(id) ON UPDATE NO ACTION ON DELETE CASCADE);
                CREATE UNIQUE INDEX IF NOT EXISTS index_datafiles_id ON datafiles (id);
                CREATE INDEX IF NOT EXISTS index_datafiles_fileUri ON datafiles (fileUri);
                CREATE INDEX IF NOT EXISTS index_datafiles_gameId ON datafiles (gameId);
                CREATE INDEX IF NOT EXISTS index_datafiles_lastIndexedAt ON datafiles (lastIndexedAt);
                PRAGMA user_version = 9;
            `);
            await db.prepare("INSERT OR REPLACE INTO games (id, fileName, fileUri, title, systemId, lastIndexedAt, isFavorite) VALUES (?, ?, ?, ?, ?, ?, 0)")
                .run([GAME_ID, fileName, fileUri, fileName, systemId, Date.now()]);
            await db.prepare("PRAGMA wal_checkpoint(TRUNCATE)").all();
        } finally {
            await db.close();
        }
    }
}

class Configuration {
    static core(cores: Core[], configuration?: UserConfiguration): Core | undefined {
        const requested = configuration?.core?.core;
        return requested && requested !== "default" ? cores.find(({ id }) => id === requested) : cores[0];
    }

    static groups(system: System, { id }: Core): ConfigurationGroup[] {
        const options = CORE_OPTIONS[system.id]?.[id.replace("lemuroid.", "")];
        return id.startsWith("lemuroid.") && options ? [{ key: system.id, title: "Core Options", options }, GENERAL] : [GENERAL];
    }
}

export const onImportResource = Cores.import;

export async function* onListResources() {
    for await (const { directory, ...core } of Cores.installed()) yield core;
}

export async function* onCheckUpdates(query: UpdateQuery) {
    if (query.kind === "resource") yield* Cores.index();
}

export const onFetchUpdate = (candidate: CoreUpdate, { directory }: { directory: PluginCacheDirectory }) => Cores.install(candidate, directory);

export const onConfigure = async (pkg: Package, userConfiguration?: UserConfiguration): Promise<ConfigurationResult> => {
    const system = SYSTEMS[pkg.platform];
    const cores = await Cores.forPlatform(pkg.platform, system);
    const selected = Configuration.core(cores, userConfiguration);
    const groups = Configuration.groups(system, selected ?? cores[0]);
    return {
        schema: "lemuroid/v1",
        groups: [{
            key: "core",
            title: "Core",
            options: [{
                key: "core",
                title: "Core",
                description: "The libretro core that runs this game. Install more in Lemuroid resources.",
                type: "select",
                default: "default",
                choices: [
                    { key: "default", label: `Console default (${cores[0].label})` },
                    ...cores.map(({ id, label }) => ({ key: id, label })),
                ],
            }],
        }, ...groups],
        values: {
            core: { core: selected && userConfiguration?.core?.core || "default" },
            ...Settings.values(groups, userConfiguration),
        },
    };
};

export const onLaunch = async (args: EmulatorLaunchArgs<Options, BatteryStorage>) => {
    if (!installed) throw new EmulatorNotInstalledError("com.swordfish.lemuroid", "Install Lemuroid, then launch again.");
    const fs = args.filesystem;
    const { platform } = args.launchSet[0].package;
    const system = SYSTEMS[platform];
    const selected = Configuration.core(await Cores.forPlatform(platform, system), args.userConfiguration);
    if (!selected) throw new Error("The core selected for this game is not installed. Install it in Lemuroid resources or select another.");
    core = selected.id;
    const command = fs.mount("/Lemuroid.apk", installed.apk, { mode: "rx" });
    const internal = `/android/data/guests/${installed.name}/files`;
    const external = `/android/external/files/guests/${installed.name}`;
    fs.mount("/android/data", caches.data, { mode: "rwx" });
    fs.mount(external, caches.files, { mode: "rwx" });
    /** Lemuroid only opens the cores it ships, so an installed one takes the file name of the default. */
    const slot = system.cores.find(id => core === `lemuroid.${id}`) ?? system.cores[0];
    fs.mount(`${internal}/cores/${Cores.fileName(slot)}`, await Cores.library(selected), { mode: "rx" });

    const options = args.configuration.options();
    Settings.apply(options, Configuration.groups(system, selected), args.userConfiguration);
    if (system.id === "nds") options.cores.nds = slot;
    const preferences = `${internal}/harmony_prefs/harmony_options`;
    fs.mount(preferences);
    fs.mount(`${preferences}/prefs.data`, args.configuration.render()["prefs.data"], { mode: "rw" });

    let firmware = 0;
    for (const [name, md5] of Object.entries(system.firmware ?? {})) {
        const file = await args.firmwareStore.open({ md5 }).catch(() => null);
        if (!file) continue;
        fs.mount(`${internal}/system/${name}`, file, { mode: "r" });
        firmware++;
    }
    if (system.firmwareRequired && firmware === 0) {
        throw new Error(`Lemuroid requires ${Object.keys(system.firmware!).join(" or ")}. Import it into Polymer, then launch again.`);
    }

    states = fs.mount("/States", args.saveStates.directory, { mode: "rwx" });
    const game = fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });
    const name = game.split("/").at(-1)!;
    const memory = `${external}/saves/${name.replace(/\.[^.]+$/, "")}.srm`;
    if (system.battery && args.storage.battery) fs.mount(memory, args.storage.battery, { mode: "rw" });
    await Library.add(name, `file://${game.split("/").map(encodeURIComponent).join("/")}`, system.id);

    script = new Channel();
    const snapshot = await args.saveStates.quickResume?.state.bytes();
    const header = new TextEncoder().encode(`${core}\0`);
    const quickResume = snapshot && snapshot.length > header.length && header.every((byte, index) => snapshot[index] === byte)
        ? args.saveStates.quickResume : null;
    const state = quickResume && snapshot && fs.mount("/QuickResume/state", snapshot.subarray(header.length), { mode: "r" });
    startup = Lemuroid.start({ memory: fs.path(memory) })
        .then(() => state ? Lemuroid.load(state) : undefined)
        .catch(error => console.error(`polymer lemuroid: ${error}`))
        .finally(() => { startup = undefined; });
    return {
        command,
        intent: {
            activity: "com.swordfish.lemuroid.app.shared.game.ExternalGameLauncherActivity",
            action: "android.intent.action.VIEW",
            data: `lemuroid://com.swordfish.lemuroid/play-game/id/${GAME_ID}`,
        },
        hooks: { graphics: ["opengl" as const], input: [], scripts: [{ script: android, input: androidInput, channel: script, library: Cores.fileName(slot) }] },
        surfaces: [{ index: 0, resolution: Lemuroid.resolution }],
        quickResume,
    };
};

export const onPauseResume = async ({ pauseState }: PauseResumeContext) => {
    if (startup) {
        let timer: ReturnType<typeof setTimeout>;
        const timeout = new Promise<never>((_, reject) => {
            timer = setTimeout(() => reject(new Error("Lemuroid is still starting")), 10_000);
        });
        await Promise.race([startup, timeout]).finally(() => clearTimeout(timer));
    }
    if (!await Lemuroid.send({ paused: pauseState === "pause" })) throw new Error(`Lemuroid could not ${pauseState} the game`);
};

export const onStateSave = ({ slot, directory }: StateContext) => Lemuroid.save(`${core}.slot${slot}.state`, directory);

export const onStateResume = ({ slot }: StateContext) => Lemuroid.load(`${states}/${core}.slot${slot}.state`);

export const onQuit = ({ directory }: QuitContext) =>
    Lemuroid.save(`${core}.quick-resume.state`, directory, Array.from(new TextEncoder().encode(`${core}\0`)));

export default {
    onCheckUpdates, onFetchUpdate, onImportResource, onListResources, onConfigure, onLaunch, onPauseResume, onStateSave, onStateResume, onQuit,
};
