import type { BundledCore } from "pkg:cores.ts";

/** The libretro pad names a button by its place on a Super Nintendo pad, whose A is on the right. */
const BY_POSITION = { 96: 97, 97: 96, 99: 100, 100: 99 };
const MEGA_DRIVE = { 96: 100, 99: 102, 100: 99, 102: 96 };
const WONDERSWAN = { 99: 19, 100: 22, 102: 20, 103: 21, 104: 105, 105: 103 };

const PLAYSTATION_BIOS = {
    "scph101.bin": "6e3735ff4c7dc899ee98981385f6f3d0",
    "scph7001.bin": "1e68c231d0896b7eadcad1d7d8e76129",
    "scph5501.bin": "490f666e1afb15b7362b406ed1cea246",
    "scph1001.bin": "924e392ed05558ffdb115408c263dccf",
};

const SEGA_CD_BIOS = {
    "bios_CD_E.bin": "e66fa1dc5820d254611fdcdba0662372",
    "bios_CD_J.bin": "278a9397d192149e84e820ac621a8edd",
    "bios_CD_U.bin": "2efd74e3232ff260e371b99f84024f7f",
};

export type System = Readonly<{
    /** Lemuroid's name for the system. */
    id: string;
    /** The cores Lemuroid has for the system, its default first. */
    cores: readonly [BundledCore, ...BundledCore[]];
    /** The libretro pad's key code for each key code that differs from it. */
    keys: Readonly<Record<number, number>>;
    /** Whether the core's save memory is a plain copy of the cartridge's. */
    battery?: boolean;
    /** The MD5 digest of each system file, by the name its core opens. */
    firmware?: Readonly<Record<string, string>>;
    firmwareRequired?: boolean;
}>;

export const SYSTEMS: Readonly<Record<string, System>> = {
    ATARI_2600: { id: "atari2600", cores: ["stella"], keys: BY_POSITION },
    ATARI_7800: { id: "atari7800", cores: ["prosystem"], keys: BY_POSITION },
    ATARI_LYNX: { id: "lynx", cores: ["handy"], keys: { 99: 109, 108: 102, 109: 103 }, firmware: { "lynxboot.img": "fcd403db69f54290b51035d82f835e7b" }, firmwareRequired: true },
    BANDAI_WS: { id: "ws", cores: ["mednafen_wswan"], keys: WONDERSWAN, battery: true },
    BANDAI_WSC: { id: "wsc", cores: ["mednafen_wswan"], keys: WONDERSWAN, battery: true },
    NEC_TG16: { id: "pce", cores: ["mednafen_pce_fast"], keys: {} },
    NINTENDO_GB: { id: "gb", cores: ["gambatte"], keys: {}, battery: true },
    NINTENDO_GBA: { id: "gba", cores: ["mgba"], keys: {}, battery: true },
    NINTENDO_GBC: { id: "gbc", cores: ["gambatte"], keys: {}, battery: true },
    NINTENDO_N64: { id: "n64", cores: ["mupen64plus_next_gles3"], keys: { ...BY_POSITION, 105: 104 } },
    NINTENDO_NDS: { id: "nds", cores: ["melonds", "desmume"], keys: {}, battery: true },
    NINTENDO_NES: { id: "nes", cores: ["fceumm"], keys: {}, battery: true },
    NINTENDO_SNES: { id: "snes", cores: ["snes9x"], keys: {}, battery: true },
    SEGA_CD: { id: "scd", cores: ["genesis_plus_gx"], keys: MEGA_DRIVE, firmware: SEGA_CD_BIOS, firmwareRequired: true },
    SEGA_GEN: { id: "md", cores: ["genesis_plus_gx"], keys: MEGA_DRIVE, battery: true },
    SEGA_GG: { id: "gg", cores: ["genesis_plus_gx"], keys: BY_POSITION, battery: true },
    SEGA_SMS: { id: "sms", cores: ["genesis_plus_gx"], keys: BY_POSITION, battery: true },
    SNK_NGP: { id: "ngp", cores: ["mednafen_ngp"], keys: BY_POSITION },
    SNK_NGPC: { id: "ngc", cores: ["mednafen_ngp"], keys: BY_POSITION },
    SONY_PSP: { id: "psp", cores: ["ppsspp"], keys: BY_POSITION },
    SONY_PSX: { id: "psx", cores: ["pcsx_rearmed"], keys: BY_POSITION, firmware: PLAYSTATION_BIOS },
};
