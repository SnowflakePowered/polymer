import { caches, installed } from "polymer:plugin";
import type { BatteryStorage, EmulatorLaunchArgs } from "polymer:api";
import { android } from "pkg:hooks/android.ts";

export const onLaunch = (args: EmulatorLaunchArgs<unknown, BatteryStorage>) => {
    if (!installed) throw new Error("Install My Boy! on this device, then launch again.");
    const fs = args.filesystem;
    const command = fs.mount("/MyBoy.apk", installed.apk, { mode: "rx" });
    const game = fs.mount("/Game", args.launchSet[0].package, { mode: "rx" });
    const files = `/android/external/files/guests/${installed.name}`;
    fs.mount("/android/data", caches.data, { mode: "rwx" });
    fs.mount(files, caches.files, { mode: "rwx" });
    if (args.storage.battery) {
        const stem = game.split("/").at(-1)!.replace(/\.[^.]+$/, "");
        fs.mount(`${files}/saves/${stem}.sav`, args.storage.battery, { mode: "rw" });
    }
    return {
        command,
        intent: {
            activity: "com.pixelrespawn.linkboy.MainActivity",
            action: "android.intent.action.VIEW",
            data: `content://gg.polymer.documents/document/${encodeURIComponent(game)}`,
        },
        hooks: { graphics: ["opengl" as const], input: [], scripts: [android] },
        surfaces: [{ index: 0 }],
    };
};

export default { onLaunch };
