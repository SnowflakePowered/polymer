import type { Package } from "polymer:api";

const N64_SAVES: Readonly<Record<string, string>> = {
    ".eeprom": "CLB N3D NAB NAD NAG NB6 NB7 NBC NBD NBH NBK NBM NBN NBV NCG NCH NCR NCT NCU NCW NCX NCZ ND2 ND6 NDO NDQ NDR NDU NDY NEA NEP NER NEV NF2 NFG NFH NFU NFW NFX NFY NGC NGE NGL NGT NGU NGV NHA NHF NHP NIC NIJ NIM NIR NJK NJM NK2 NKA NKI NKT NLB NLL NLR NM8 NMG NMI NML NMO NMR NMS NMU NMV NMW NMX NMZ NN6 NNA NNB NOS NP2 NPD NPG NPP NPT NPW NPY NR7 NRA NRC NRS NRZ NS3 NS6 NSA NSC NSN NSS NSU NSV NSW NT6 NTB NTC NTJ NTM NTN NTP NTR NTW NTX NUB NVL NVY NWC NWQ NWU NXO NYK NYS",
    ".ram": "CDZ CFZ CPS CZL NA2 NAL NB5 NFZ NG6 NGP NHY NIB NJ5 NJG NKG NMF NOB NP4 NP6 NPA NPE NPM NPS NRE NRI NS4 NSI NT3 NTE NUM NUT NVB NVP NW2 NWL NWX NYW NZL",
    ".flash": "CP2 NAF NCC NCK NCV NDA NDP NJF NKJ NM6 NMQ NP3 NPF NPN NPO NRH NSQ NT9 NW4 NZS",
};

const N64_SAVE_IDS = new Map(Object.entries(N64_SAVES).flatMap(([suffix, ids]) => ids.split(" ").map(id => [id, suffix] as const)));

const N64_HOMEBREW_SAVES = [undefined, ".eeprom", ".eeprom", ".ram", ".ram", ".flash", ".ram"];

const MEGA_DRIVE_EEPROM = new Set([
    "092ad8896ea7784d2feb7f17b1a348562588a361c50de6ade722a5c5cce698d5",
    "0d476b9f1c7245d408a2c1a6d22bc0f37e7fe3be9850b7d9c9fac5b18f616511",
    "162edaaaf77a3ccdb693c46cf63fdd273eab31ac6b64bc2f450b0c09db9ceef7",
    "18920dea1147e1cc0fbafc0ee15524627c47f4211eebf14d4eff36d0b4d7e3f8",
    "1b28d7f1a8eb4c43afa06de8ea98290368b6ec00ec0c1c16de27ce33d892a051",
    "1d36e581171c29cae09457954589916d9e0cfeee193a049f358be428fc7c6421",
    "2007029b0fb227feaa7ef2de7e189270e52c81bc291241a4b5130c78993bc7b9",
    "212c70be20c8a29f11c5392a06207e43c2bff07e716a4d3cbf2d046f684a3cef",
    "2de062b59934a4dc7a4bbc0a012b86a7674597be7ef04f8cb78d088cee8a9eee",
    "36303fc447c433ebc69c3d4df86c783c86b383e0acead1c19595f13269e248f5",
    "390dcd13bbde5e5aab352c456c3ab7d40df60edaae65687cda4598cb1387a3d6",
    "43e68f99620bb3dd0ff3b28d232ae43c5b6489716c4cde09725ab4b71704937e",
    "524e7e61c6096e920ca263a4ed208c002a4ef6cfc17bfda60bf9ecb63c975951",
    "52cc1c3e7abed5bb3887fe5a5af96a763a8072faad19a1042a61a2567026d705",
    "553eb97741c52e2c3ce668960c1f70231514f7fa3532f7cadcf370bb28ff1efe",
    "57fa3662f589929d180648090104f8c802894602a6f660755121cb44918f382c",
    "5aa7e5ccb1931c688f4f0cadea5d4b41440c6c4bbaad83b6bab547ceede31c1d",
    "5b735b443102f771bc7db49dcf34de640c10d212f5cb4af1251d956751f21072",
    "69a05a0f73bc6b3f5b5c7aff53bb0a1db8fab4af8eee0c84d92e503214a156a1",
    "6b2ac36f624f914ad26e32baa87d1253aea9dcfc13d2a5842ecdd2bd4a7a43b9",
    "77ff023aa9f88aeb1605d3060b1331b816752b12b64ff2fe95d4a9f3c5dff946",
    "7f7e1059671a99405e3782cd9b4e5d4025ee4bb122a89357b95b0fcac512f74f",
    "81a30f887132792896796d0aebce628d7c092f3b2642b83bf2fc78f7c940ce34",
    "8958d7d382aa99d91122564397a5aa438c26f4bab2c20626756f7802b2467624",
    "8aa5b0aa8f550a42aa0dfe5c200dcf4bc344e9b114a0c056acced3374441ece0",
    "8bdd2fa68e70f727f6c86f8266ec703457e09c2940cbd8f82c3760e2177b88fe",
    "8d905c863b73a1522f6ea734d630beae1b824b9eecb63f899534c02efbde20fd",
    "9209241472f0e78f23405bb265c7c108c25413d9a01ec1455f4e2d17d80c188c",
    "98f36274e4d73feefaba0e812024a6cecda2d864a2cbed7363b9d357f2e6a582",
    "9ee77c144505a10940976bb48e32600c83d5910c737612868ff6088faf3eb7f4",
    "a24174cdbe188efabda887f4c7ad492d0cb36b74265a90b2af8c2a5b480f4e7f",
    "b13f1e31bf6ba739e4cffd98374263b3421b3a61c4873e30dbc866198736e880",
    "b90e9d7ecd74980c422ed72575a36d4d378302136faafbc365474e5d037b30fa",
    "c2daef4bb84f6d4e52caf9a28d9f2561642d3b7e749dc62f12a2587ee77d1222",
    "cfb45fad6dada893ae2ac93eb5bbd36d2de6c5973430f4018cdcb1a53fdfdb12",
    "d52223c45d0c29a00003a9782227b775b66640dbfc92bdb9346565c4f97b8cad",
    "d758864efa18da7a8a87dce32a5b61a8067fb60846696a9588956bc316e480f9",
    "d90d4ca8d00b4dade6d21650da2264fa64016daa779215ac06adfc04da31d610",
    "ec3b97adf166b2e4e9ef402ac79ce9d458a932996b7fd259cd55db81adb496a6",
]);

const GBA_SAVE_OVERRIDES: Readonly<Record<string, string | undefined>> = {
    A2YE: undefined, ALUE: ".eeprom", AR8E: ".eeprom", AROP: ".eeprom", BR4J: ".flash",
};

const GBA_SAVE_IDENTIFIERS = [
    ["SRAM_V", ".ram"], ["SRAM_F_V", ".ram"], ["EEPROM_V", ".eeprom"],
    ["FLASH_V", ".flash"], ["FLASH512_V", ".flash"], ["FLASH1M_V", ".flash"],
] as const;

const NES_EEPROM_MAPPERS = [16, 157, 159];

const WONDERSWAN_SAVES: Readonly<Record<number, string>> = {
    0x01: ".ram", 0x02: ".ram", 0x03: ".ram", 0x04: ".ram", 0x05: ".ram",
    0x10: ".eeprom", 0x20: ".eeprom", 0x50: ".eeprom",
};

export class AresBattery {
    static readonly detectors: Readonly<Record<string, (pkg: Package) => Promise<string | undefined>>> = {
        NINTENDO_GB: async pkg => AresBattery.gameBoy(await pkg.binary.bytes()),
        NINTENDO_GBC: async pkg => AresBattery.gameBoy(await pkg.binary.bytes()),
        NINTENDO_GBA: async pkg => AresBattery.gameBoyAdvance(await pkg.binary.bytes()),
        NINTENDO_NES: async pkg => AresBattery.famicom(await pkg.binary.bytes()),
        NINTENDO_SNES: async () => ".ram",
        NINTENDO_N64: async pkg => AresBattery.nintendo64(await pkg.binary.bytes()),
        SEGA_GEN: async pkg => MEGA_DRIVE_EEPROM.has(await pkg.binary.digest("sha2")) ? ".eeprom" : ".ram",
        SEGA_32X: async pkg => MEGA_DRIVE_EEPROM.has(await pkg.binary.digest("sha2")) ? ".eeprom" : ".ram",
        SEGA_GG: async () => ".ram",
        SEGA_SMS: async () => ".ram",
        BANDAI_WS: async pkg => AresBattery.wonderSwan(await pkg.binary.bytes()),
        BANDAI_WSC: async pkg => AresBattery.wonderSwan(await pkg.binary.bytes()),
        SNK_NGP: async () => ".sav",
        SNK_NGPC: async () => ".sav",
    };

    static suffix(console: string, pkg: Package): Promise<string | undefined> {
        return AresBattery.detectors[console]?.(pkg).catch(() => undefined) ?? Promise.resolve(undefined);
    }

    static gameBoy(rom: Uint8Array): string | undefined {
        if (rom.length < 0x150 || rom[0x104] !== 0xce || rom[0x105] !== 0xed) return undefined;
        return rom[0x147] === 0x22 ? ".eeprom" : ".ram";
    }

    static gameBoyAdvance(rom: Uint8Array): string | undefined {
        if (rom.length < 0xc0 || rom[0xb2] !== 0x96) return undefined;
        const text = new TextDecoder("latin1").decode(rom);
        const code = text.slice(0xac, 0xb0);
        if (code in GBA_SAVE_OVERRIDES) return GBA_SAVE_OVERRIDES[code];
        return GBA_SAVE_IDENTIFIERS.find(([identifier]) => text.includes(identifier))?.[1];
    }

    static famicom(rom: Uint8Array): string | undefined {
        if (rom.length < 16 || rom[0] !== 0x4e || rom[1] !== 0x45 || rom[2] !== 0x53 || rom[3] !== 0x1a) return undefined;
        const nes2 = (rom[7] & 0x0c) === 0x08;
        const mapper = (rom[6] >> 4) | (rom[7] & 0xf0) | (nes2 ? (rom[8] & 0x0f) << 8 : 0);
        return NES_EEPROM_MAPPERS.includes(mapper) ? ".eeprom" : ".ram";
    }

    static nintendo64(rom: Uint8Array): string | undefined {
        const header = AresBattery.n64Header(rom);
        if (!header) return undefined;
        const id = String.fromCharCode(header[0x3b], header[0x3c], header[0x3d]);
        if (id[1] === "E" && id[2] === "D") return N64_HOMEBREW_SAVES[header[0x3f] >> 4];
        return AresBattery.n64Special(id, String.fromCharCode(header[0x3e]), header[0x3f]) ?? N64_SAVE_IDS.get(id);
    }

    static n64Header(rom: Uint8Array): Uint8Array | undefined {
        if (rom.length < 0x40) return undefined;
        const order = [[0x80, 0x37, 0x12, 0x40, [0, 1, 2, 3]], [0x37, 0x80, 0x40, 0x12, [1, 0, 3, 2]], [0x40, 0x12, 0x37, 0x80, [3, 2, 1, 0]]] as const;
        const swap = order.find(([a, b, c, d]) => rom[0] === a && rom[1] === b && rom[2] === c && rom[3] === d)?.[4];
        return swap && Uint8Array.from({ length: 0x40 }, (_, index) => rom[(index & ~3) + swap[index & 3]]);
    }

    static n64Special(id: string, region: string, revision: number): string | undefined {
        const japan = region === "J";
        switch (id) {
            case "N3H": return japan ? ".ram" : "";
            case "ND3": case "ND4": case "NDK": case "NWT": return japan ? ".eeprom" : "";
            case "NSM": case "NWR": return ".eeprom";
            case "NK4": return japan && revision < 2 ? ".ram" : ".eeprom";
        }
        return undefined;
    }

    static wonderSwan(rom: Uint8Array): string | undefined {
        if (rom.length < 0x10000 || (rom[0] === 0x50 && rom[1] === 0x4b)) return undefined;
        return WONDERSWAN_SAVES[rom[rom.length - 16 + 11]];
    }
}
