import { AresRtc, S3511aClock } from "pkg:codecs/clocks.ts";

export default AresRtc.codec({ size: S3511aClock.SIZE, toAres: S3511aClock.valid, fromAres: S3511aClock.valid });
