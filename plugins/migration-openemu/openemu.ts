import { connect } from "polymer:database";
import type { Discovery, MigratedMetadata, OnDiscover, PluginDatabase } from "polymer:api";

const STORE = "Library.storedata";
const CORE_DATA_EPOCH_SECONDS = 978307200;

type Row = Record<string, unknown>;

class OpenEmuLibrary {
    constructor(readonly database: PluginDatabase, private readonly prefix: string) {}

    static async open(root: FileSystemDirectoryHandle): Promise<OpenEmuLibrary> {
        try {
            const store = await root.getFileHandle(STORE);
            return new OpenEmuLibrary(await connect(store), "");
        } catch (error) {
            if (!(error instanceof DOMException) || error.name !== "NotFoundError") throw error;
        }
        const library = await root.getDirectoryHandle("Game Library");
        return new OpenEmuLibrary(await connect(await library.getFileHandle(STORE)), "Game Library/");
    }

    async columns(table: string): Promise<Set<string>> {
        const rows = await this.database.prepare(`SELECT name FROM pragma_table_info('${table}')`).all<{ name: string }>();
        return new Set(rows.map(row => row.name));
    }

    async select(table: string, wanted: readonly string[]): Promise<Row[]> {
        const present = await this.columns(table);
        if (!present.has("Z_PK")) return [];
        const list = ["Z_PK", ...wanted].map(column => present.has(column) ? column : `NULL AS ${column}`).join(", ");
        return this.database.prepare(`SELECT ${list} FROM ${table}`).all();
    }

    async categories(): Promise<Map<unknown, [string, string][]>> {
        const byGame = new Map<unknown, [string, string][]>();
        const names = new Map((await this.select("ZABSTRACTCOLLECTION", ["ZNAME"])).map(row => [row.Z_PK, row.ZNAME]));
        const tables = await this.database.prepare("SELECT name FROM sqlite_master WHERE type = 'table'").all<{ name: string }>();
        for (const { name } of tables.filter(table => /^Z_\d+GAMES$/.test(table.name))) {
            const columns = [...await this.columns(name)];
            const collection = columns.find(column => /^Z_\d+COLLECTIONS$/.test(column));
            const game = columns.find(column => /^Z_\d+GAMES$/.test(column));
            if (!collection || !game) continue;
            for (const link of await this.database.prepare(`SELECT ${collection} AS collection, ${game} AS game FROM ${name}`).all()) {
                const title = names.get(link.collection);
                const slug = typeof title === "string" ? title.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "") : "";
                if (slug) byGame.set(link.game, [...byGame.get(link.game) ?? [], [`user.category.${slug}`, title as string]]);
            }
        }
        return byGame;
    }

    async discover(): Promise<Discovery> {
        const games = new Map((await this.select("ZGAME", ["ZNAME", "ZGAMEDESCRIPTION", "ZRATING"])).map(row => [row.Z_PK, row]));
        const categories = await this.categories();
        const roms = await this.select("ZROM", ["ZLOCATION", "ZFAVORITE", "ZPLAYCOUNT", "ZPLAYTIME", "ZLASTPLAYED", "ZGAME"]);
        return {
            folders: [`${this.prefix}roms`],
            files: roms.filter(rom => typeof rom.ZLOCATION === "string" && rom.ZLOCATION !== "").map(rom => {
                const location = rom.ZLOCATION as string;
                return {
                    path: location.startsWith("file:") ? decodeURIComponent(new URL(location).pathname) : `${this.prefix}roms/${decodeURIComponent(location)}`,
                    metadata: this.metadata(rom, games.get(rom.ZGAME), categories.get(rom.ZGAME) ?? []),
                };
            }),
        };
    }

    metadata(rom: Row, game: Row | undefined, categories: readonly [string, string][]): MigratedMetadata {
        const entries: [string, unknown][] = [
            ["meta.title", game?.ZNAME],
            ["meta.description", game?.ZGAMEDESCRIPTION],
            ["user.rating", Math.min(Number(game?.ZRATING ?? 0), 5) / 5],
            ["user.favorite", Boolean(rom.ZFAVORITE)],
            ["play.count", Number(rom.ZPLAYCOUNT ?? 0)],
            ["play.time", Number(rom.ZPLAYTIME ?? 0)],
            ["play.last", rom.ZLASTPLAYED == null ? 0 : Math.round((Number(rom.ZLASTPLAYED) + CORE_DATA_EPOCH_SECONDS) * 1000)],
            ...categories,
        ];
        return Object.fromEntries(entries.filter((entry): entry is [string, string | number | boolean] =>
            entry[1] === true || (typeof entry[1] === "string" && entry[1].trim() !== "") || (typeof entry[1] === "number" && Number.isFinite(entry[1]) && entry[1] > 0)));
    }
}

export const onDiscover: OnDiscover = async root => {
    const library = await OpenEmuLibrary.open(root);
    try {
        return await library.discover();
    } finally {
        await library.database.close();
    }
};
