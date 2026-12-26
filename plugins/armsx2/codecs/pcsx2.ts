import type { FolderCodec, Playstation2File, Playstation2Save } from "polymer:savegame";

const SUPERBLOCK = "_pcsx2_superblock";
const PRIVATE = "_pcsx2_";
const EMPTY = new Uint8Array();

type Files = Readonly<Record<string, Uint8Array>>;
type IndexEntry = { order?: number };

class Utf8 {
    static encode(text: string): Uint8Array {
        const bytes: number[] = [];
        for (const [unit, hex] of encodeURIComponent(text).matchAll(/%([0-9A-F]{2})|./gs)) {
            bytes.push(hex === undefined ? unit.charCodeAt(0) : parseInt(hex, 16));
        }
        return Uint8Array.from(bytes);
    }

    static decode(bytes: Uint8Array): string | undefined {
        try {
            return decodeURIComponent(Array.from(bytes, byte => `%${byte.toString(16).padStart(2, "0")}`).join(""));
        } catch {
            return undefined;
        }
    }
}

class Pcsx2Folder {
    static index(save: Playstation2Save): Uint8Array {
        const index: Record<string, { order?: number, timeCreated: number, timeModified: number }> = {
            $ROOT: { timeCreated: 0, timeModified: 0 },
        };
        save.files.forEach((file, order) => {
            index[file.name] = { order, timeCreated: 0, timeModified: 0 };
        });
        return Utf8.encode(JSON.stringify(index));
    }

    static order(files: Files, root: string): Record<string, IndexEntry> {
        const index = files[`${root}/_pcsx2_index`];
        const text = index && Utf8.decode(index);
        try {
            const parsed = text ? JSON.parse(text) : undefined;
            return parsed && typeof parsed === "object" ? parsed : {};
        } catch {
            return {};
        }
    }

    static save(files: Files, root: string): Playstation2Save | null {
        const order = Pcsx2Folder.order(files, root);
        const prefix = `${root}/`;
        const saveFiles: Playstation2File[] = Object.entries(files)
            .filter(([path]) => path.startsWith(prefix))
            .map(([path, data]) => [path.slice(prefix.length), data] as const)
            .filter(([name]) => !name.includes("/") && !name.startsWith(PRIVATE))
            .map(([name, data]) => ({ name, dirent: files[`${root}/_pcsx2_meta/${name}`] ?? EMPTY, data }));
        if (saveFiles.length === 0) return null;
        const rank = (file: Playstation2File) => order[file.name]?.order ?? Number.MAX_SAFE_INTEGER;
        saveFiles.sort((a, b) => rank(a) - rank(b) || (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
        return { name: root, dirent: files[`${root}/_pcsx2_meta_directory`] ?? EMPTY, files: saveFiles };
    }
}

export default {
    deletedPrefix: "_pcsx2_deleted_",

    build({ context, saves }) {
        const files: Record<string, Uint8Array> = { [SUPERBLOCK]: context.superblock };
        for (const save of saves) {
            files[`${save.name}/_pcsx2_meta_directory`] = save.dirent;
            for (const file of save.files) {
                files[`${save.name}/${file.name}`] = file.data;
                files[`${save.name}/_pcsx2_meta/${file.name}`] = file.dirent;
            }
            files[`${save.name}/_pcsx2_index`] = Pcsx2Folder.index(save);
        }
        return files;
    },

    split({ files }) {
        const superblock = files[SUPERBLOCK];
        if (superblock === undefined) return null;
        const roots = new Set(Object.keys(files)
            .filter(path => path.includes("/"))
            .map(path => path.slice(0, path.indexOf("/")))
            .filter(root => !root.startsWith(PRIVATE)));
        return {
            context: { superblock },
            entries: [...roots].map(name => ({ name, save: Pcsx2Folder.save(files, name) })),
        };
    },
} satisfies FolderCodec<Playstation2Save>;
