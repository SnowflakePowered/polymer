import type { BundledCore } from "pkg:cores.ts";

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
    /** Whether the core's save memory is a plain copy of the cartridge's. */
    battery?: boolean;
    /** The MD5 digest of each system file, by the name its core opens. */
    firmware?: Readonly<Record<string, string>>;
    firmwareRequired?: boolean;
}>;

export const SYSTEMS: Readonly<Record<string, System>> = {
    ATARI_2600: { id: "atari2600", cores: ["stella"] },
    ATARI_7800: { id: "atari7800", cores: ["prosystem"] },
    ATARI_LYNX: { id: "lynx", cores: ["handy"], firmware: { "lynxboot.img": "fcd403db69f54290b51035d82f835e7b" }, firmwareRequired: true },
    BANDAI_WS: { id: "ws", cores: ["mednafen_wswan"], battery: true },
    BANDAI_WSC: { id: "wsc", cores: ["mednafen_wswan"], battery: true },
    NEC_TG16: { id: "pce", cores: ["mednafen_pce_fast"] },
    NINTENDO_GB: { id: "gb", cores: ["gambatte"], battery: true },
    NINTENDO_GBA: { id: "gba", cores: ["mgba"], battery: true },
    NINTENDO_GBC: { id: "gbc", cores: ["gambatte"], battery: true },
    NINTENDO_N64: { id: "n64", cores: ["mupen64plus_next_gles3"] },
    NINTENDO_NDS: { id: "nds", cores: ["melonds", "desmume"], battery: true },
    NINTENDO_NES: { id: "nes", cores: ["fceumm"], battery: true },
    NINTENDO_SNES: { id: "snes", cores: ["snes9x"], battery: true },
    SEGA_CD: { id: "scd", cores: ["genesis_plus_gx"], firmware: SEGA_CD_BIOS, firmwareRequired: true },
    SEGA_GEN: { id: "md", cores: ["genesis_plus_gx"], battery: true },
    SEGA_GG: { id: "gg", cores: ["genesis_plus_gx"], battery: true },
    SEGA_SMS: { id: "sms", cores: ["genesis_plus_gx"], battery: true },
    SNK_NGP: { id: "ngp", cores: ["mednafen_ngp"] },
    SNK_NGPC: { id: "ngc", cores: ["mednafen_ngp"] },
    SONY_PSP: { id: "psp", cores: ["ppsspp"] },
    SONY_PSX: { id: "psx", cores: ["pcsx_rearmed"], firmware: PLAYSTATION_BIOS },
};
