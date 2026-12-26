import { caches, installed } from "polymer:plugin";
import { Channel } from "polymer:channel";
import { connect } from "polymer:database";
import { download } from "polymer:download";
import type {
    BatteryStorage, EmulatorLaunchArgs, FileEntry, PauseResumeContext, QuitContext, StateContext,
} from "polymer:api";
import { android } from "pkg:hooks/android.ts";
import { CORES, CORES_URL, SYSTEMS, type System } from "pkg:systems.ts";

const GAME_ID = 1;
const BOOT_DEADLINE_MS = 60_000;

let script: Channel | null = null;
let states = "";

class Lemuroid {
    static async send(message: object): Promise<boolean> {
        if (!script) throw new Error("Lemuroid is not running");
        return (await script.request(new TextEncoder().encode(JSON.stringify(message))))[0] === 1;
    }

    static async start(message: object): Promise<void> {
        const deadline = Date.now() + BOOT_DEADLINE_MS;
        while (!await Lemuroid.send(message)) {
            if (Date.now() >= deadline) throw new Error("the game did not start");
            await new Promise(resolve => setTimeout(resolve, 100));
        }
    }

    static async save(name: string, directory: StateContext["directory"]): Promise<FileEntry> {
        if (!await Lemuroid.send({ save: `${states}/${name}` })) throw new Error(`Lemuroid did not write ${name}`);
        for await (const entry of directory) {
            if (entry.kind === "file" && entry.name === name) return entry;
        }
        throw new Error(`Lemuroid did not write ${name}`);
    }

    static async load(path: string): Promise<void> {
        if (!await Lemuroid.send({ load: path })) throw new Error(`Lemuroid did not load ${path}`);
    }

    static async fetchCore({ core }: System): Promise<void> {
        const name = `lib${core}_libretro_android.so`;
        await download(`${CORES_URL}/lemuroid_core_${core}/src/main/jniLibs/arm64-v8a/${name}`, caches.cores.open(name), CORES[core]);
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

export const onLaunch = async (args: EmulatorLaunchArgs<unknown, BatteryStorage>) => {
    if (!installed) throw new Error("Install Lemuroid, then launch again.");
    const fs = args.filesystem;
    const system = SYSTEMS[args.launchSet[0].package.platform];
    const command = fs.mount("/Lemuroid.apk", installed.apk, { mode: "rx" });
    const internal = `/android/data/guests/${installed.name}/files`;
    const external = `/android/external/files/guests/${installed.name}`;
    fs.mount("/android/data", caches.data, { mode: "rwx" });
    fs.mount(external, caches.files, { mode: "rwx" });
    await Lemuroid.fetchCore(system);
    fs.mount(`${internal}/cores`, caches.cores, { mode: "rx" });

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
    const quickResume = args.saveStates.quickResume;
    const state = quickResume && fs.mount("/QuickResume/state", quickResume.state, { mode: "r" });
    Lemuroid.start({ keys: system.keys, memory: fs.path(memory) })
        .then(() => state ? Lemuroid.load(state) : undefined)
        .catch(error => console.error(`polymer lemuroid: ${error}`));
    return {
        command,
        intent: {
            activity: "com.swordfish.lemuroid.app.shared.game.ExternalGameLauncherActivity",
            action: "android.intent.action.VIEW",
            data: `lemuroid://com.swordfish.lemuroid/play-game/id/${GAME_ID}`,
        },
        hooks: { graphics: ["opengl" as const], input: [], scripts: [{ script: android, channel: script }] },
        surfaces: [{ index: 0 }],
        quickResume,
    };
};

export const onPauseResume = async ({ pauseState }: PauseResumeContext) => {
    if (!await Lemuroid.send({ paused: pauseState === "pause" })) throw new Error(`Lemuroid could not ${pauseState} the game`);
};

export const onStateSave = ({ slot, directory }: StateContext) => Lemuroid.save(`slot${slot}.state`, directory);

export const onStateResume = ({ slot }: StateContext) => Lemuroid.load(`${states}/slot${slot}.state`);

export const onQuit = ({ directory }: QuitContext) => Lemuroid.save("quick-resume.state", directory);

export default { onLaunch, onPauseResume, onStateSave, onStateResume, onQuit };
