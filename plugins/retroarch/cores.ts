import type { DirectoryEntry, PluginCacheDirectory, Resource, ResourceUpdate } from "polymer:api";
import { machines } from "polymer:consolespec";
import { caches, config } from "polymer:plugin";
import { resources } from "polymer:resources";
import { osIdentifier } from "polymer:sys";
import { download } from "polymer:download";
import { unarchive } from "polymer:unarchive";

const targets: Record<string, string> = {
    "win-x64": "windows/x86_64",
    "linux-x64": "linux/x86_64",
    "linux-arm64": "linux/aarch64",
};
const suffix = osIdentifier === "win-x64" ? ".dll" : ".so";
const base = "https://buildbot.libretro.com/nightly/" + targets[osIdentifier] + "/latest/";
const systems: Record<string, string[]> = {
    "3do": ["PANASONIC_3DO"], "3ds": ["NINTENDO_3DS"], atari_2600: ["ATARI_2600"], atari_5200: ["ATARI_5200"],
    atari_7800: ["ATARI_7800"], atari_jaguar: ["ATARI_JAGUAR"], atari_lynx: ["ATARI_LYNX"],
    colecovision: ["COLECO_CV"], dreamcast: ["SEGA_DC"], nes: ["NINTENDO_NES"],
    game_boy: ["NINTENDO_GB", "NINTENDO_GBC"], game_boy_advance: ["NINTENDO_GBA"],
    gamecube: ["NINTENDO_GCN"], n64: ["NINTENDO_N64"], nintendo_64: ["NINTENDO_N64"],
    cdi: ["PHILIPS_CDI"], intellivision: ["MATTEL_INT"], fm_towns: ["FUJITSU_FMT"],
    fb_alpha: ["ARCADE_MAME"], mame: ["ARCADE_MAME"], hbmame: ["ARCADE_MAME"],
    odyssey2: ["MAGNAVOX_O2"], neo_geo_cd: ["SNK_NGCD"], vectrex: ["GCE_VECTREX"],
    supervision: ["WATARA_SV"], xbox: ["MICROSOFT_XBOX"], xbox_360: ["MICROSOFT_X360"],
    playstation3: ["SONY_PS3"], playstation4: ["SONY_PS4"], wiiu: ["NINTENDO_WIIU"],
    nds: ["NINTENDO_NDS"], super_nes: ["NINTENDO_SNES"], virtual_boy: ["NINTENDO_VB"],
    master_system: ["SEGA_SMS", "SEGA_GG"], mega_drive: ["SEGA_GEN"],
    sega_saturn: ["SEGA_SAT"], neogeo: ["SNK_NG"], neo_geo_pocket: ["SNK_NGP", "SNK_NGPC"],
    pc_engine: ["NEC_TG16", "NEC_SGFX", "NEC_TGCD"], pc_fx: ["NEC_PCFX"],
    playstation: ["SONY_PSX"], playstation2: ["SONY_PS2"], playstation_portable: ["SONY_PSP"],
    playstation_vita: ["SONY_PSV"], wonderswan: ["BANDAI_WS", "BANDAI_WSC"],
};

const databases: Record<string, string> = {
    "Nintendo - Game Boy": "NINTENDO_GB", "Nintendo - Game Boy Color": "NINTENDO_GBC",
    "Nintendo - Game Boy Advance": "NINTENDO_GBA", "Nintendo - Wii": "NINTENDO_WII",
    "Nintendo - Nintendo 64DD": "NINTENDO_N64DD", "Nintendo - Nintendo DSi": "NINTENDO_DSI",
    "Nintendo - Nintendo Entertainment System": "NINTENDO_NES", "Nintendo - Family Computer Disk System": "NINTENDO_FDS",
    "Nintendo - Super Nintendo Entertainment System": "NINTENDO_SNES", "Nintendo - Satellaview": "NINTENDO_BS",
    "Nintendo - Sufami Turbo": "NINTENDO_SFT", "Sega - Game Gear": "SEGA_GG",
    "Sega - Master System - Mark III": "SEGA_SMS", "Sega - Mega Drive - Genesis": "SEGA_GEN",
    "Sega - Mega-CD - Sega CD": "SEGA_CD", "Sega - 32X": "SEGA_32X", "Sega - SG-1000": "SEGA_SG1000",
};

type CoreSource = { file: string; platforms: string[]; target: string };
export type CoreUpdate = ResourceUpdate<CoreSource>;
type Core = Resource & CoreSource & { directory: DirectoryEntry };

export class Cores {
    static associations(value: unknown) {
        return String(value ?? "").split(",").map(pair => pair.split("=").map(part => part.trim()));
    }

    static async *installed(): AsyncGenerator<Core> {
        const supported = new Set(machines().map(machine => machine.id));
        for await (const directory of resources) {
            if (directory.kind !== "directory" || directory.name.startsWith(".")) continue;
            const root = resources.directory(directory.name);
            try {
                const core = JSON.parse(await root.open("core.json", { read: false }).text()) as Resource & CoreSource;
                if (core.target !== osIdentifier || !root.open(core.file, { read: false }).size) continue;
                const extra = this.associations(config.associations).filter(([id]) => id === core.id).map(([, platform]) => platform);
                const platforms = [...new Set([...core.platforms, ...extra])].filter(id => supported.has(id));
                yield { ...core, id: directory.name, directory, platforms };
            } catch (error) { console.warn("Ignoring incomplete core", directory.name, error); }
        }
    }

    static async forPlatform(platform: string) {
        const available: Core[] = [];
        for await (const core of this.installed()) if (core.platforms.includes(platform)) available.push(core);
        const preferred = this.associations(config.defaults).find(([id]) => id === platform)?.[1];
        return available.sort((a, b) => Number(b.id === preferred) - Number(a.id === preferred) || a.label.localeCompare(b.label));
    }

    static async *index(): AsyncGenerator<CoreUpdate> {
        if (!targets[osIdentifier]) return;
        const response = await fetch(base + ".index-extended");
        if (!response.ok) throw new Error("Core index request failed: " + response.status);
        const index = await response.text();
        const archive = caches.downloads.open("info.zip", { read: false });
        const metadata = caches.downloads.directory("info");
        await download("https://buildbot.libretro.com/assets/frontend/info.zip", archive, { maxByteLength: 16777216 });
        await metadata.delete();
        await unarchive(archive, metadata);
        for (const line of index.trim().split(/\r?\n/)) {
            const [date, checksum, zip] = line.trim().split(/\s+/);
            if (!zip?.endsWith("_libretro" + suffix + ".zip") || !/^[\w.-]+$/.test(zip)) continue;
            const file = zip.slice(0, -4);
            const id = file.split("_libretro")[0].toLowerCase();
            const info = await metadata.open(id + "_libretro.info", { read: false }).text().catch(() => "");
            const fields = Object.fromEntries([...info.matchAll(/^(\w+)\s*=\s*"([^"]*)"/gm)].map(match => [match[1], match[2]]));
            const additional = (fields.database ?? "").split("|").map(name => databases[name]).filter(Boolean);
            const platforms = [...new Set([...(systems[fields.systemid] ?? []), ...additional])];
            yield {
                kind: "resource", id, category: "Cores", label: fields.display_name || id,
                authors: fields.authors?.split("|") ?? [], executable: true, version: date + "-" + checksum,
                description: [fields.systemname, fields.license, fields.supported_extensions].filter(Boolean).join(" · "),
                source: { file, target: osIdentifier, platforms },
            };
        }
    }

    static async install(candidate: CoreUpdate, directory: PluginCacheDirectory) {
        const { source, id, version, label, category } = candidate;
        if (source.target !== osIdentifier || !targets[osIdentifier]) throw new Error("Incompatible core build");
        const archive = caches.downloads.open(source.file + ".zip", { read: false });
        await download(base + source.file + ".zip", archive, { maxByteLength: 512 * 1024 ** 2 });
        await unarchive(archive, directory);
        const binary = directory.open(source.file, { read: false });
        if (!binary.size || await binary.digest("crc32") !== version.split("-").at(-1)) {
            throw new Error("Core build changed during download. Refresh the catalog and retry.");
        }
        const writer = directory.open("core.json", { read: false, write: true }).writable!.getWriter();
        await writer.write(JSON.stringify({ ...source, id, version, label, category, executable: true }));
        await writer.close();
    }
}
