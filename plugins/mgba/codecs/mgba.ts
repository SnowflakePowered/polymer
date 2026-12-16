import type { BatterySave, FolderCodec } from "polymer:savegame";

const EMPTY = new Uint8Array();
const FILE = "battery.sav";
const NAME = "battery";
const FOOTER = 16;
const CLOCK = 18;
const ALARM_DEFAULT = Uint8Array.of(0x00, 0x80);

class S3511aClock {
    static valid(bytes: Uint8Array | undefined): bytes is Uint8Array {
        if (bytes?.length !== CLOCK) return false;
        const time = new DataView(bytes.buffer, bytes.byteOffset, bytes.length).getBigUint64(8, true);
        return time !== 0n && time !== 0xffffffffffffffffn;
    }

    static fromFooter(footer: Uint8Array, previous: Uint8Array | undefined): Uint8Array | undefined {
        const clock = new Uint8Array(CLOCK);
        clock.set(footer);
        clock.set(previous?.length === CLOCK ? previous.subarray(FOOTER) : ALARM_DEFAULT, FOOTER);
        return S3511aClock.valid(clock) ? clock : undefined;
    }
}

export default {
    build({ saves }) {
        const parts = saves[0]?.parts ?? {};
        const save = parts["save.bin"] ?? EMPTY;
        const rtc = parts["rtc.bin"];
        const footer = S3511aClock.valid(rtc) ? rtc.subarray(0, FOOTER) : EMPTY;
        const file = new Uint8Array(save.length + footer.length);
        file.set(save);
        file.set(footer, save.length);
        return { [FILE]: file };
    },

    split({ files, context }) {
        const file = files[FILE];
        if (file === undefined) return null;
        const footerAt = file.length % 256 === FOOTER ? file.length - FOOTER : file.length;
        const parts: BatterySave["parts"] = { "save.bin": file.subarray(0, footerAt) };
        const clock = footerAt < file.length ? S3511aClock.fromFooter(file.subarray(footerAt), context["rtc.bin"]) : undefined;
        if (clock) parts["rtc.bin"] = clock;
        return { entries: [{ name: NAME, save: { name: NAME, parts } }] };
    },
} satisfies FolderCodec<BatterySave>;
