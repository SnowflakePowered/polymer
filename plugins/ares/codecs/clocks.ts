import type { BatterySave, FolderCodec } from "polymer:savegame";

const EMPTY = new Uint8Array();
const FILE = "battery.rtc";
const NAME = "battery";

class HostTime {
    static valid(bytes: Uint8Array, offset: number): boolean {
        const time = new DataView(bytes.buffer, bytes.byteOffset, bytes.length).getBigUint64(offset, true);
        return time !== 0n && time !== 0xffffffffffffffffn;
    }
}

export class S3511aClock {
    static readonly SIZE = 18;

    static valid(bytes: Uint8Array | undefined): Uint8Array | undefined {
        return bytes?.length === S3511aClock.SIZE && HostTime.valid(bytes, 8) ? bytes : undefined;
    }
}

export class Mbc3Clock {
    static readonly ARES_SIZE = 13;

    static toAres(bytes: Uint8Array | undefined): Uint8Array | undefined {
        if (bytes?.length !== 48) return undefined;
        const ares = new Uint8Array(Mbc3Clock.ARES_SIZE);
        for (let register = 0; register < 5; register++) ares[register] = bytes[20 + 4 * register];
        ares.set(bytes.subarray(40, 48), 5);
        return ares;
    }

    static fromAres(bytes: Uint8Array): Uint8Array | undefined {
        if (bytes.length !== Mbc3Clock.ARES_SIZE || !HostTime.valid(bytes, 5)) return undefined;
        const clock = new Uint8Array(48);
        for (let register = 0; register < 5; register++) {
            clock[4 * register] = bytes[register];
            clock[20 + 4 * register] = bytes[register];
        }
        clock.set(bytes.subarray(5), 40);
        return clock;
    }
}

type AresClock = {
    size?: number,
    toAres(rtc: Uint8Array | undefined): Uint8Array | undefined,
    fromAres(bytes: Uint8Array): Uint8Array | undefined,
};

export class AresRtc {
    static codec(clock: AresClock): FolderCodec<BatterySave> {
        return {
            build({ saves }) {
                const parts = saves[0]?.parts ?? {};
                return { [FILE]: clock.toAres(parts["rtc.bin"]) ?? parts["ares.rtc"] ?? EMPTY };
            },

            split({ files }) {
                const bytes = files[FILE];
                if (bytes === undefined) return null;
                const parts: BatterySave["parts"] = {};
                if (bytes.length > 0 && bytes.length !== clock.size) {
                    parts["ares.rtc"] = bytes;
                } else if (bytes.length > 0) {
                    const canonical = clock.fromAres(bytes);
                    if (canonical) parts["rtc.bin"] = canonical;
                }
                return { entries: [{ name: NAME, save: { name: NAME, parts } }] };
            },
        };
    }
}
