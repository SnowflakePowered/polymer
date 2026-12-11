import type { OnDiscover } from "polymer:api";

type Metadata = Record<string, string | number | boolean>;
type Value = string | number | boolean | undefined;
type Entry = { path: string, metadata: Metadata };

const ENTITIES: Record<string, string> = { amp: "&", lt: "<", gt: ">", quot: "\"", apos: "'" };
const TIMESTAMP = /^(\d{4})(\d{2})(\d{2})T(\d{2})(\d{2})(\d{2})$/;
const ABSOLUTE = /^([A-Za-z]:)?[\\/]/;

const text = (value: string): Value => value && value !== "unknown" ? value : undefined;
const flag = (value: string): Value => value === "true" || undefined;
const positive = (value: string): Value => Number(value) > 0 && Number.isFinite(Number(value)) ? Number(value) : undefined;

const FIELDS: readonly (readonly [string, string, (value: string) => Value])[] = [
    ["name", "meta.title", text],
    ["desc", "meta.description", text],
    ["publisher", "meta.publisher", text],
    ["developer", "meta.publisher", text],
    ["genre", "meta.genre", text],
    ["releasedate", "meta.releasedate", value => {
        const match = TIMESTAMP.exec(value);
        return match && !value.startsWith("19700101") ? `${match[1]}-${match[2]}-${match[3]}` : undefined;
    }],
    ["rating", "user.rating", value => Number(value) > 0 ? Math.min(Number(value), 1) : undefined],
    ["favorite", "user.favorite", flag],
    ["hidden", "user.hidden", flag],
    ["playcount", "play.count", positive],
    ["playtime", "play.time", positive],
    ["lastplayed", "play.last", value => {
        const [, year, month, day, hour, minute, second] = (TIMESTAMP.exec(value) ?? []).map(Number);
        return year ? new Date(year, month - 1, day, hour, minute, second).getTime() : undefined;
    }],
];

class EsLibrary {
    readonly folders = new Set<string>();
    readonly files = new Map<string, Entry>();
    private readonly systems = new Map<string, string>();
    romDirectory = "../ROMs";

    constructor(private readonly root: FileSystemDirectoryHandle) {}

    static decode(value: string): string {
        return value.replace(/&(#x[0-9a-f]+|#\d+|\w+);/gi, (whole, name: string) =>
            name[0] === "#" ? String.fromCodePoint(Number(name.replace(/^#x/i, "0x").replace("#", ""))) : ENTITIES[name] ?? whole);
    }

    static children(xml: string): Map<string, string> {
        return new Map([...xml.matchAll(/<(\w+)>([\s\S]*?)<\/\1>/g)].map(([, tag, value]) => [tag, EsLibrary.decode(value.trim())]));
    }

    static normalize(path: string): string {
        return path.replaceAll("\\", "/").replace(/\/\.(?=\/)/g, "").replace(/(?<!^)\/{2,}/g, "/").replace(/(?<=[^/:])\/+$/, "");
    }

    static missing(error: unknown): boolean {
        return error instanceof DOMException && (error.name === "NotFoundError" || error.name === "TypeMismatchError");
    }

    async read(...path: string[]): Promise<string | undefined> {
        try {
            let directory = this.root;
            for (const name of path.slice(0, -1)) directory = await directory.getDirectoryHandle(name);
            return await (await (await directory.getFileHandle(path.at(-1)!)).getFile()).text();
        } catch (error) {
            if (EsLibrary.missing(error)) return undefined;
            throw error;
        }
    }

    async *entries(name: string): AsyncGenerator<[string, FileSystemHandle]> {
        let directory: FileSystemDirectoryHandle;
        try {
            directory = await this.root.getDirectoryHandle(name);
        } catch (error) {
            if (EsLibrary.missing(error)) return;
            throw error;
        }
        yield* (directory as FileSystemDirectoryHandle & { entries(): AsyncIterable<[string, FileSystemHandle]> }).entries();
    }

    expand(path: string): string {
        return EsLibrary.normalize(path.replace("%ROMPATH%", this.romDirectory).replace("%ESPATH%", "..").replace(/^~(?=[\\/]|$)/, ".."));
    }

    entry(path: string): Entry {
        const key = EsLibrary.normalize(path);
        const entry = this.files.get(key) ?? { path: key, metadata: {} };
        this.files.set(key, entry);
        return entry;
    }

    async loadSettings(): Promise<void> {
        const settings = await this.read("settings", "es_settings.xml") ?? "";
        const romDirectory = /<string\s+name="ROMDirectory"\s+value="([^"]*)"/.exec(settings)?.[1];
        if (romDirectory) this.romDirectory = this.expand(EsLibrary.decode(romDirectory));
        for (const file of [["custom_systems", "es_systems.xml"], ["es_systems.cfg"]]) {
            for (const [, body] of (await this.read(...file) ?? "").matchAll(/<system>([\s\S]*?)<\/system>/g)) {
                const fields = EsLibrary.children(body);
                const [name, path] = [fields.get("name"), fields.get("path")];
                if (name && path && !this.systems.has(name)) this.systems.set(name, this.expand(path));
            }
        }
    }

    async loadGamelists(): Promise<void> {
        for await (const [system, handle] of this.entries("gamelists")) {
            const xml = handle.kind === "directory" ? await this.read("gamelists", system, "gamelist.xml") : undefined;
            if (!xml) continue;
            const folder = this.systems.get(system) ?? `${this.romDirectory}/${system}`;
            this.folders.add(folder);
            for (const [, body] of xml.matchAll(/<game\b[^>]*>([\s\S]*?)<\/game>/g)) this.addGame(folder, EsLibrary.children(body));
        }
    }

    addGame(folder: string, fields: Map<string, string>): void {
        const path = fields.get("path");
        if (!path) return;
        const { metadata } = this.entry(ABSOLUTE.test(path) ? path : `${folder}/${path.replace(/^\.[\\/]/, "")}`);
        for (const [tag, key, parse] of FIELDS) {
            const value = parse(fields.get(tag) ?? "");
            if (value !== undefined) metadata[key] ??= value;
        }
    }

    async loadCollections(): Promise<void> {
        for await (const [file, handle] of this.entries("collections")) {
            const name = /^custom-(.+)\.cfg$/.exec(file)?.[1];
            const slug = name?.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "");
            if (handle.kind !== "file" || !name || !slug) continue;
            for (const line of (await this.read("collections", file) ?? "").split(/\r?\n/)) {
                if (line.trim()) this.entry(this.expand(line)).metadata[`user.category.${slug}`] = name;
            }
        }
    }
}

export const onDiscover: OnDiscover = async root => {
    const library = new EsLibrary(root);
    await library.loadSettings();
    await library.loadGamelists();
    await library.loadCollections();
    return {
        folders: library.folders.size ? [...library.folders] : [library.romDirectory],
        files: [...library.files.values()].map(({ path, metadata }) => Object.keys(metadata).length ? { path, metadata } : { path }),
    };
};

export default { onDiscover };
