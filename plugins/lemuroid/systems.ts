export const CORES_URL = "https://raw.githubusercontent.com/Swordfish90/LemuroidCores/1194b7dcc6208f8dd62b55b66753fde7838dbc91";

export const CORES = {
    fceumm: { byteLength: 4213712, sha256: "a47b7abf60d5cf964e320b7db164379eef0201f05319a248f3f7591308aa2778" },
    gambatte: { byteLength: 4739808, sha256: "546c3f3a5517518b74258290983164638561c47fc779588f702a5cc215a5ec59" },
    genesis_plus_gx: { byteLength: 12803504, sha256: "9c958d1fe2c060cf824aaa503751e32c9c819d0b3a3584c959a32cb954c3a000" },
    handy: { byteLength: 929160, sha256: "8da01c2bc5f92d648baa70b7f6e702b800485343516e18035e6665574b4881e5" },
    mednafen_ngp: { byteLength: 500952, sha256: "acfdafc719373d37c7ab5423f02a6b0d41153a6af5db940b4adb0819e1fa528d" },
    mednafen_pce_fast: { byteLength: 4188264, sha256: "6487d7828b48d1f63d2233e45f5aa909f91543114355bf326364f430a37a32e9" },
    mednafen_wswan: { byteLength: 1315744, sha256: "b7f879b3dc0ad2aef221d040bc580b9fd44193179745a8d775a59d2e812fb771" },
    melonds: { byteLength: 5619448, sha256: "71f305fa273d27c57eb438fd3447a4c33bbd2f321ead9ac7d5c46d6a707d760d" },
    mgba: { byteLength: 3176776, sha256: "fbb03681b7d7ea4fa04bac0f60a005d9fcdc732ece3df1b715fabc19d1f9b2ab" },
    mupen64plus_next_gles3: { byteLength: 6178504, sha256: "c7e44a9f6bfc67411a76d0253e12b546cd36746cc5adf2fffe68146544fe8d7a" },
    pcsx_rearmed: { byteLength: 1493064, sha256: "1c32c21dcc488889db7556bd0bd11c72219228f8d35d36bc30c640472af21fd3" },
    ppsspp: { byteLength: 22314440, sha256: "2d5370602e07df1e5bc0fb20467cff52aafa8ccbade904b5d7f60b3eebd2ff23" },
    prosystem: { byteLength: 185640, sha256: "a4cccee6c86de93e3af14b8dcea47383cb7a6502fe84685ed29ad830b70f5dec" },
    snes9x: { byteLength: 2934288, sha256: "4e5dc9199967f23bca5a8f56142f737ecd110b75afd05b2b90df6bf622b2806b" },
    stella: { byteLength: 5780320, sha256: "3154ccca93fa67d6bcabe1fe47cc5e69299501a5617ba005769757cd15450c2b" },
};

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
    core: keyof typeof CORES;
    /** The libretro pad's key code for each key code that differs from it. */
    keys: Readonly<Record<number, number>>;
    /** Whether the core's save memory is a plain copy of the cartridge's. */
    battery?: boolean;
    /** The MD5 digest of each system file, by the name its core opens. */
    firmware?: Readonly<Record<string, string>>;
    firmwareRequired?: boolean;
}>;

export const SYSTEMS: Readonly<Record<string, System>> = {
    ATARI_2600: { id: "atari2600", core: "stella", keys: BY_POSITION },
    ATARI_7800: { id: "atari7800", core: "prosystem", keys: BY_POSITION },
    ATARI_LYNX: { id: "lynx", core: "handy", keys: { 99: 109, 108: 102, 109: 103 }, firmware: { "lynxboot.img": "fcd403db69f54290b51035d82f835e7b" }, firmwareRequired: true },
    BANDAI_WS: { id: "ws", core: "mednafen_wswan", keys: WONDERSWAN, battery: true },
    BANDAI_WSC: { id: "wsc", core: "mednafen_wswan", keys: WONDERSWAN, battery: true },
    NEC_TG16: { id: "pce", core: "mednafen_pce_fast", keys: {} },
    NINTENDO_GB: { id: "gb", core: "gambatte", keys: {}, battery: true },
    NINTENDO_GBA: { id: "gba", core: "mgba", keys: {}, battery: true },
    NINTENDO_GBC: { id: "gbc", core: "gambatte", keys: {}, battery: true },
    NINTENDO_N64: { id: "n64", core: "mupen64plus_next_gles3", keys: { ...BY_POSITION, 105: 104 } },
    NINTENDO_NDS: { id: "nds", core: "melonds", keys: {}, battery: true },
    NINTENDO_NES: { id: "nes", core: "fceumm", keys: {}, battery: true },
    NINTENDO_SNES: { id: "snes", core: "snes9x", keys: {}, battery: true },
    SEGA_CD: { id: "scd", core: "genesis_plus_gx", keys: MEGA_DRIVE, firmware: SEGA_CD_BIOS, firmwareRequired: true },
    SEGA_GEN: { id: "md", core: "genesis_plus_gx", keys: MEGA_DRIVE, battery: true },
    SEGA_GG: { id: "gg", core: "genesis_plus_gx", keys: BY_POSITION, battery: true },
    SEGA_SMS: { id: "sms", core: "genesis_plus_gx", keys: BY_POSITION, battery: true },
    SNK_NGP: { id: "ngp", core: "mednafen_ngp", keys: BY_POSITION },
    SNK_NGPC: { id: "ngc", core: "mednafen_ngp", keys: BY_POSITION },
    SONY_PSP: { id: "psp", core: "ppsspp", keys: BY_POSITION },
    SONY_PSX: { id: "psx", core: "pcsx_rearmed", keys: BY_POSITION, firmware: PLAYSTATION_BIOS },
};
