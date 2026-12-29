import { caches, installed, EmulatorNotInstalledError } from "polymer:plugin";
import { Channel } from "polymer:channel";
import { connect } from "polymer:database";
import type { BatteryStorage, ConfigurationResult, EmulatorLaunchArgs, Package, UserConfiguration } from "polymer:api";
import { android } from "pkg:hooks/android/android.ts";
import androidInput from "pkg:hooks/android/input.toml";
import { GROUPS, Settings, type ConfigurationGroup, type Options } from "pkg:settings.ts";

const GAME_TYPES: Record<string, number> = { NINTENDO_GBA: 0, NINTENDO_GBC: 1, NINTENDO_GB: 2 };

/** My Boy! keeps scaling in its screen layouts, so the hook script does it instead. */
const DISPLAY: ConfigurationGroup = {
    key: "display",
    title: "Display",
    options: [{
        key: "scaling",
        title: "Scaling",
        type: "select",
        default: "fit",
        choices: [
            { key: "fit", label: "Keep Aspect Ratio" },
            { key: "integer", label: "Integer Scaling" },
            { key: "stretch", label: "Stretch" },
        ],
    }],
};

class Library {
    /** My Boy! only opens games in its library, by their file name without its extension. */
    static async add(title: string, uri: string, type: number): Promise<void> {
        const db = await connect(caches.data.open("databases/games.db", { read: true, write: true, create: true }), { readOnly: false });
        try {
            await db.exec(`
                CREATE TABLE IF NOT EXISTS room_master_table (id INTEGER PRIMARY KEY, identity_hash TEXT);
                INSERT OR REPLACE INTO room_master_table (id, identity_hash) VALUES (42, '59abb6256b55e00e9bf50599b68c9b3d');
                CREATE TABLE IF NOT EXISTS games (title TEXT NOT NULL, canonicalTitle TEXT, uri TEXT NOT NULL, type INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(title));
                CREATE TABLE IF NOT EXISTS recents (title TEXT NOT NULL, patchedTitle TEXT, timestamp INTEGER NOT NULL DEFAULT CURRENT_TIMESTAMP, PRIMARY KEY(title));
                CREATE TABLE IF NOT EXISTS favorites (title TEXT NOT NULL, PRIMARY KEY(title));
                PRAGMA user_version = 5;
            `);
            await db.prepare("INSERT OR REPLACE INTO games (title, uri, type) VALUES (?, ?, ?)").run([title, uri, type]);
            await db.prepare("PRAGMA wal_checkpoint(TRUNCATE)").all();
        } finally {
            await db.close();
        }
    }
}

export const onConfigure = (_pkg: Package, userConfiguration?: UserConfiguration): ConfigurationResult => ({
    schema: "myboy/v1",
    groups: [DISPLAY, ...GROUPS],
    values: Settings.values([DISPLAY, ...GROUPS], userConfiguration),
});

export const onLaunch = async (args: EmulatorLaunchArgs<Options, BatteryStorage>) => {
    if (!installed) throw new EmulatorNotInstalledError("com.fastemulator.gba", "Install My Boy! on this device, then launch again.");
    const fs = args.filesystem;
    const command = fs.mount("/MyBoy.apk", installed.apk, { mode: "rx" });
    const game = fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });
    const files = `/android/external/files/guests/${installed.name}`;
    fs.mount("/android/data", caches.data, { mode: "rwx" });
    fs.mount(files, caches.files, { mode: "rwx" });
    const stem = game.split("/").at(-1)!.replace(/\.[^.]+$/, "");
    await Library.add(stem, `file://${game.split("/").map(encodeURIComponent).join("/")}`, GAME_TYPES[args.launchSet[0].package.platform]);
    if (args.storage.battery) {
        fs.mount(`${files}/saves/${stem}.sav`, args.storage.battery, { mode: "rw" });
    }
    Settings.apply(args.configuration.options(), GROUPS, args.userConfiguration);
    const datastore = `/android/data/guests/${installed.name}/files/datastore`;
    fs.mount(datastore);
    fs.mount(`${datastore}/settings.preferences_pb`, args.configuration.render()["settings.preferences_pb"], { mode: "rw" });

    const script = new Channel();
    script.request(new TextEncoder().encode(String(Settings.values([DISPLAY], args.userConfiguration).display.scaling)))
        .catch(error => console.error(`polymer myboy: ${error}`));
    return {
        command,
        intent: {
            activity: "com.pixelrespawn.linkboy.MainActivity",
            action: "android.intent.action.VIEW",
            data: `content://gg.polymer.frontend.documents/document/${encodeURIComponent(game)}`,
        },
        hooks: { graphics: ["opengl" as const], input: [], scripts: [{ script: android, input: androidInput, channel: script }] },
        surfaces: [{ index: 0, resolution: args.console === "NINTENDO_GBA" ? [240, 160] : [160, 144] }],
    };
};

export default { onConfigure, onLaunch };
