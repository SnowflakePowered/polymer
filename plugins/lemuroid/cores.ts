import type { DirectoryEntry, FileEntry, OnImportResource, PluginCacheDirectory, Resource, ResourceUpdate } from "polymer:api";
import { caches } from "polymer:plugin";
import { download } from "polymer:download";
import { importFiles, resources } from "polymer:resources";
import { unarchive } from "polymer:unarchive";
import type { System } from "pkg:systems.ts";

const SUFFIX = "_libretro_android.so";
const BUILDBOT = "https://buildbot.libretro.com/nightly/android/latest/arm64-v8a/";
const INFO = "https://buildbot.libretro.com/assets/frontend/info.zip";
const LEMUROID = "https://raw.githubusercontent.com/Swordfish90/LemuroidCores/1194b7dcc6208f8dd62b55b66753fde7838dbc91";
const EM_AARCH64 = 183;

/** The cores Lemuroid ships. */
export const BUNDLED = {
    desmume: { label: "DeSmuME", byteLength: 3993576, sha256: "d1ecc0bad6ad6ff573b88315202eb1ffdf7ba4da18c1709c098e1f2744276e0c" },
    fceumm: { label: "FCEUmm", byteLength: 4213712, sha256: "a47b7abf60d5cf964e320b7db164379eef0201f05319a248f3f7591308aa2778" },
    gambatte: { label: "Gambatte", byteLength: 4739808, sha256: "546c3f3a5517518b74258290983164638561c47fc779588f702a5cc215a5ec59" },
    genesis_plus_gx: { label: "Genesis Plus GX", byteLength: 12803504, sha256: "9c958d1fe2c060cf824aaa503751e32c9c819d0b3a3584c959a32cb954c3a000" },
    handy: { label: "Handy", byteLength: 929160, sha256: "8da01c2bc5f92d648baa70b7f6e702b800485343516e18035e6665574b4881e5" },
    mednafen_ngp: { label: "Mednafen NGP", byteLength: 500952, sha256: "acfdafc719373d37c7ab5423f02a6b0d41153a6af5db940b4adb0819e1fa528d" },
    mednafen_pce_fast: { label: "PCEFast", byteLength: 4188264, sha256: "6487d7828b48d1f63d2233e45f5aa909f91543114355bf326364f430a37a32e9" },
    mednafen_wswan: { label: "Beetle Cygne", byteLength: 1315744, sha256: "b7f879b3dc0ad2aef221d040bc580b9fd44193179745a8d775a59d2e812fb771" },
    melonds: { label: "MelonDS", byteLength: 5619448, sha256: "71f305fa273d27c57eb438fd3447a4c33bbd2f321ead9ac7d5c46d6a707d760d" },
    mgba: { label: "mGBA", byteLength: 3176776, sha256: "fbb03681b7d7ea4fa04bac0f60a005d9fcdc732ece3df1b715fabc19d1f9b2ab" },
    mupen64plus_next_gles3: { label: "Mupen64Plus", byteLength: 6178504, sha256: "c7e44a9f6bfc67411a76d0253e12b546cd36746cc5adf2fffe68146544fe8d7a" },
    pcsx_rearmed: { label: "PCSXReARMed", byteLength: 1493064, sha256: "1c32c21dcc488889db7556bd0bd11c72219228f8d35d36bc30c640472af21fd3" },
    ppsspp: { label: "PPSSPP", byteLength: 22314440, sha256: "2d5370602e07df1e5bc0fb20467cff52aafa8ccbade904b5d7f60b3eebd2ff23" },
    prosystem: { label: "ProSystem", byteLength: 185640, sha256: "a4cccee6c86de93e3af14b8dcea47383cb7a6502fe84685ed29ad830b70f5dec" },
    snes9x: { label: "Snes9x", byteLength: 2934288, sha256: "4e5dc9199967f23bca5a8f56142f737ecd110b75afd05b2b90df6bf622b2806b" },
    stella: { label: "Stella", byteLength: 5780320, sha256: "3154ccca93fa67d6bcabe1fe47cc5e69299501a5617ba005769757cd15450c2b" },
};

export type BundledCore = keyof typeof BUNDLED;

const SYSTEMS: Record<string, string[]> = {
    atari_2600: ["ATARI_2600"], atari_7800: ["ATARI_7800"], atari_lynx: ["ATARI_LYNX"], nes: ["NINTENDO_NES"],
    game_boy: ["NINTENDO_GB", "NINTENDO_GBC"], game_boy_advance: ["NINTENDO_GBA"], n64: ["NINTENDO_N64"],
    nintendo_64: ["NINTENDO_N64"], nds: ["NINTENDO_NDS"], super_nes: ["NINTENDO_SNES"],
    master_system: ["SEGA_SMS", "SEGA_GG"], mega_drive: ["SEGA_GEN"], neo_geo_pocket: ["SNK_NGP", "SNK_NGPC"],
    pc_engine: ["NEC_TG16"], playstation: ["SONY_PSX"], playstation_portable: ["SONY_PSP"],
    wonderswan: ["BANDAI_WS", "BANDAI_WSC"],
};

const DATABASES: Record<string, string> = {
    "Nintendo - Game Boy": "NINTENDO_GB", "Nintendo - Game Boy Color": "NINTENDO_GBC",
    "Nintendo - Game Boy Advance": "NINTENDO_GBA", "Nintendo - Nintendo Entertainment System": "NINTENDO_NES",
    "Nintendo - Super Nintendo Entertainment System": "NINTENDO_SNES", "Sega - Game Gear": "SEGA_GG",
    "Sega - Master System - Mark III": "SEGA_SMS", "Sega - Mega Drive - Genesis": "SEGA_GEN",
    "Sega - Mega-CD - Sega CD": "SEGA_CD",
};

type CoreSource = { file: string; platforms: string[] };
export type CoreUpdate = ResourceUpdate<CoreSource>;
type InstalledCore = Resource & CoreSource & { directory: DirectoryEntry };
/** A core that can run a system; `installed` is missing for the ones Lemuroid ships. */
export type Core = { id: string; label: string; installed?: InstalledCore };

export class Cores {
    static async *installed(): AsyncGenerator<InstalledCore> {
        for await (const directory of resources) {
            if (directory.kind !== "directory" || directory.name.startsWith(".")) continue;
            const root = resources.directory(directory.name);
            try {
                const core = JSON.parse(await root.open("core.json", { read: false }).text()) as Resource & CoreSource;
                if (root.open(core.file, { read: false }).size) yield { ...core, id: directory.name, directory };
            } catch (error) { console.warn("Ignoring incomplete core", directory.name, error); }
        }
    }

    /** The cores that run `platform`, starting with Lemuroid's default. */
    static async forPlatform(platform: string, system: System): Promise<Core[]> {
        const cores: Core[] = system.cores.map(id => ({ id: `lemuroid.${id}`, label: BUNDLED[id].label }));
        for await (const core of this.installed()) {
            if (core.platforms.includes(platform)) cores.push({ id: core.id, label: core.label, installed: core });
        }
        return cores;
    }

    static async library(core: Core): Promise<FileEntry> {
        if (core.installed) return Cores.entry(core.installed.directory, core.installed.file);
        const id = core.id.slice("lemuroid.".length) as BundledCore;
        const { byteLength, sha256 } = BUNDLED[id];
        const name = Cores.fileName(id);
        await download(`${LEMUROID}/lemuroid_core_${id}/src/main/jniLibs/arm64-v8a/${name}`, caches.cores.open(name), { byteLength, sha256 });
        return Cores.entry(caches.cores, name);
    }

    private static async entry(directory: DirectoryEntry, name: string): Promise<FileEntry> {
        for await (const entry of directory) if (entry.kind === "file" && entry.name === name) return entry;
        throw new Error(`Lemuroid could not find ${name}`);
    }

    static fileName(id: BundledCore): string {
        return `lib${id}${SUFFIX}`;
    }

    static import: OnImportResource = async (source, { directory }) => {
        const files = [...(await importFiles(source)).values()];
        const cores = files.filter(file => file.name.endsWith(SUFFIX));
        if (cores.length !== 1) throw new Error("Select exactly one libretro core for Android");
        const file = cores[0].name;
        const id = file.slice(0, -SUFFIX.length).toLowerCase();
        const bytes = await (await cores[0].getFile()).arrayBuffer();
        if (!Cores.compatible(bytes)) throw new Error("Incompatible core for arm64 Android");
        const info = `${id}_libretro.info`;
        const local = files.find(file => file.name.toLowerCase() === info);
        const { fields, platforms } = Cores.describe(local ? await (await local.getFile()).text()
            : await caches.downloads.directory("info").open(info, { read: false }).text().catch(() => ""));
        const core = { id, file, label: fields.display_name || id, version: "Local", category: "Cores", executable: true, managed: false as const, platforms };
        const binary = directory.open(file, { read: false, write: true }).writable!.getWriter();
        await binary.write(new Uint8Array(bytes));
        await binary.close();
        await Cores.record(directory, core);
        return core;
    };

    static async *index(): AsyncGenerator<CoreUpdate> {
        const response = await fetch(`${BUILDBOT}.index-extended`);
        if (!response.ok) throw new Error(`Core index request failed: ${response.status}`);
        const index = await response.text();
        const archive = caches.downloads.open("info.zip", { read: false });
        const metadata = caches.downloads.directory("info");
        await download(INFO, archive, { maxByteLength: 16 * 1024 ** 2, transient: true });
        await metadata.delete();
        await unarchive(archive, metadata);
        for (const line of index.trim().split(/\r?\n/)) {
            const [date, checksum, zip] = line.trim().split(/\s+/);
            if (!zip?.endsWith(`${SUFFIX}.zip`) || !/^[\w.-]+$/.test(zip)) continue;
            const file = zip.slice(0, -".zip".length);
            const id = file.slice(0, -SUFFIX.length).toLowerCase();
            const { fields, platforms } = Cores.describe(await metadata.open(`${id}_libretro.info`, { read: false }).text().catch(() => ""));
            if (!platforms.length) continue;
            yield {
                kind: "resource", id, category: "Cores", label: fields.display_name || id,
                authors: fields.authors?.split("|") ?? [], executable: true, version: `${date}-${checksum}`,
                description: [fields.systemname, fields.license, fields.supported_extensions].filter(Boolean).join(" · "),
                source: { file, platforms },
            };
        }
    }

    static async install({ source, id, version, label, category }: CoreUpdate, directory: PluginCacheDirectory): Promise<void> {
        const archive = caches.downloads.open(`${source.file}.zip`, { read: false });
        await download(`${BUILDBOT}${source.file}.zip?version=${encodeURIComponent(version)}`, archive, { maxByteLength: 512 * 1024 ** 2 });
        await unarchive(archive, directory);
        const binary = directory.open(source.file, { read: false });
        if (!binary.size || await binary.digest("crc32") !== version.split("-").at(-1)) {
            throw new Error("Core build changed during download. Refresh the catalog and retry.");
        }
        await Cores.record(directory, { ...source, id, version, label, category, executable: true });
    }

    private static async record(directory: PluginCacheDirectory, core: object): Promise<void> {
        const writer = directory.open("core.json", { read: false, write: true }).writable!.getWriter();
        await writer.write(JSON.stringify(core));
        await writer.close();
    }

    private static describe(info: string) {
        const fields = Object.fromEntries([...info.matchAll(/^(\w+)\s*=\s*"([^"]*)"/gm)].map(match => [match[1], match[2]]));
        const databases = (fields.database ?? "").split("|").map(name => DATABASES[name]).filter(Boolean);
        return { fields, platforms: [...new Set([...(SYSTEMS[fields.systemid] ?? []), ...databases])] };
    }

    private static compatible(bytes: ArrayBuffer): boolean {
        const view = new DataView(bytes);
        return view.byteLength >= 64 && view.getUint32(0) === 0x7f454c46 && view.getUint16(4) === 0x0201
            && view.getUint16(16, true) === 3 && view.getUint16(18, true) === EM_AARCH64;
    }
}
