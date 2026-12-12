import type { ManagedControllerDevice } from "@polymer-fe/frontend";

const files = import.meta.glob("../assets/icons/*.svg", { eager: true, query: "?raw", import: "default" }) as Record<string, string>;

const PROFILES: Readonly<Record<string, string>> = {
  "nintendo.switch.pro": "switch-pro", "nintendo.switch.joycon-left": "joycon", "nintendo.switch.joycon-right": "joycon",
  "nintendo.switch.nso-nes": "nes", "nintendo.switch.nso-snes": "snes", "nintendo.switch.nso-n64": "n64", "nintendo.switch.nso-genesis": "genesis-6",
  "nintendo.wiimote.original": "wiimote", "nintendo.wiimote.plus": "wiimote", "nintendo.wiimote.unknown": "wiimote",
};

const NAMES: readonly (readonly [RegExp, string])[] = [
  [/dualsense/i, "dualsense"], [/dualshock ?4|\bps4\b/i, "dualshock4"], [/dualshock ?3|\bps3\b/i, "dualshock3"],
  [/switch ?2 pro/i, "switch2-pro"], [/joy-?con ?2/i, "joycon2"], [/joy-?con/i, "joycon"], [/wii ?u pro/i, "wiiu-pro"], [/pro controller/i, "switch-pro"],
  [/classic controller/i, "wii-classic"], [/wii ?remote|wiimote|rvl-cnt/i, "wiimote"], [/gamecube/i, "gamecube"],
  [/super nintendo|super famicom|\bsnes\b/i, "snes"], [/nintendo 64|\bn64\b/i, "n64"], [/\bnes\b/i, "nes"], [/genesis|mega drive/i, "genesis-6"],
  [/xbox 360/i, "xbox-360"], [/xbox|xinput/i, "xbox-one"], [/playstation|sony/i, "dualsense"],
];

const PRODUCTS: Readonly<Record<string, string>> = { "054c:0268": "dualshock3", "054c:05c4": "dualshock4", "054c:09cc": "dualshock4", "054c:0ce6": "dualsense", "054c:0df2": "dualsense" };

const VENDORS: Readonly<Record<number, string>> = { 0x045e: "xbox-one", 0x054c: "dualsense", 0x057e: "switch-pro" };

export function padIcon(device: Pick<ManagedControllerDevice, "name" | "vendorId" | "productId" | "profile">, style: "outline" | "colour" = "outline"): string | undefined {
  const hex = (id: number) => id.toString(16).padStart(4, "0");
  const name = (device.profile ? PROFILES[device.profile] : undefined)
    ?? (device.vendorId === null || device.productId === null ? undefined : PRODUCTS[`${hex(device.vendorId)}:${hex(device.productId)}`])
    ?? NAMES.find(([pattern]) => pattern.test(device.name))?.[1]
    ?? (device.vendorId === null ? undefined : VENDORS[device.vendorId]);
  return name ? files[`../assets/icons/${name}-${style}.svg`] ?? files[`../assets/icons/${name}-outline.svg`] : undefined;
}
