import { caches, installed } from "polymer:plugin";
import { connect } from "polymer:database";
import type { BatteryStorage, EmulatorLaunchArgs } from "polymer:api";
import { android } from "pkg:hooks/android.ts";

const GAME_TYPES: Record<string, number> = { NINTENDO_GBA: 0, NINTENDO_GBC: 1, NINTENDO_GB: 2 };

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

export const onLaunch = async (args: EmulatorLaunchArgs<unknown, BatteryStorage>) => {
    if (!installed) throw new Error("Install My Boy! on this device, then launch again.");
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
    return {
        command,
        intent: {
            activity: "com.pixelrespawn.linkboy.MainActivity",
            action: "android.intent.action.VIEW",
            data: `content://gg.polymer.documents/document/${encodeURIComponent(game)}`,
        },
        hooks: { graphics: ["opengl" as const], input: [], scripts: [android] },
        surfaces: [{ index: 0 }],
    };
};

export default { onLaunch };
