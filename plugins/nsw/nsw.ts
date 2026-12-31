import { caches } from "polymer:plugin";
import { download } from "polymer:download";
import type { PlatformDevice } from "polymer:api";

type Asset = { name: string; size: number; digest: string; browser_download_url: string };
type Release = { tag_name: string; assets: Asset[] };

export async function onBootstrap(device: PlatformDevice): Promise<void> {
    const response = await fetch("https://api.github.com/repos/THZoria/NX_Firmware/releases/latest");
    if (!response.ok) throw new Error("Switch firmware lookup failed (HTTP " + response.status + ")");
    const release: Release = await response.json();
    const version = release.tag_name;
    if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error("Unexpected Switch firmware version");
    const installed = device.artifacts.find(a => a.id === "firmware")?.version;
    if (installed) {
        const current = installed.split(".").map(Number);
        const difference = version.split(".").map((part, i) => Number(part) - current[i]).find(n => n !== 0);
        if (!difference || difference < 0) return;
    }
    const asset = release.assets.find(a => a.name === "Firmware." + version + ".zip");
    if (!asset || !/^sha256:[a-f0-9]{64}$/.test(asset.digest) || !Number.isSafeInteger(asset.size)
        || asset.size <= 0 || asset.size > 1024 ** 3
        || asset.browser_download_url !== "https://github.com/THZoria/NX_Firmware/releases/download/" + version + "/" + asset.name) {
        throw new Error("No verified Switch firmware archive for " + version);
    }
    const sha256 = asset.digest.slice(7);
    const file = caches.firmware.open("Firmware." + version + "-" + sha256 + ".zip");
    await download(asset.browser_download_url, file, { sha256, byteLength: asset.size, maxByteLength: asset.size });
    await device.install(file);
}
