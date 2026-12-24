import { caches } from "polymer:plugin";
import { download } from "polymer:download";
import type { PlatformDevice } from "polymer:api";

const FIRMWARE = [
  { name: "PSVUPDAT.PUP", url: "http://dus01.psv.update.playstation.net/update/psv/image/2022_0209/rel_f2c7b12fe85496ec88a0391b514d6e3b/PSVUPDAT.PUP" },
  { name: "fonts/PSP2UPDAT.PUP", url: "http://dus01.psp2.update.playstation.net/update/psp2/image/2019_0924/sd_8b5f60b56c3da8365b973dba570c53a5/PSP2UPDAT.PUP" },
  { name: "preinstall/PSP2UPDAT.PUP", url: "http://dus01.psp2.update.playstation.net/update/psp2/image/2022_0209/pre_efd1ef6c1cc2fe92e72e9e783e421237/PSP2UPDAT.PUP" },
];

export async function onBootstrap(device: PlatformDevice): Promise<void> {
  for (const { name, url } of FIRMWARE) {
    const file = caches.firmware.open(`${device.id}/${name}`);
    await download(url, file);
    await device.install(file);
  }
}
