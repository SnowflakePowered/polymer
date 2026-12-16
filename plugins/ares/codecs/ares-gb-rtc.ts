import { AresRtc, Mbc3Clock } from "pkg:codecs/clocks.ts";

export default AresRtc.codec({ size: Mbc3Clock.ARES_SIZE, toAres: Mbc3Clock.toAres, fromAres: Mbc3Clock.fromAres });
