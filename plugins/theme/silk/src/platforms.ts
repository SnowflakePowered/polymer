const glyphs = import.meta.glob<string>("./platforms/*.svg", { eager: true, import: "default", query: "?raw" });
const folders = import.meta.glob<string>("./platforms/*.png", { eager: true, import: "default", query: "?url&no-inline" });

const platforms: Record<string, [string, string]> = {
  ARCADE_MAME: ["arcade", "dawn"],
  ATARI_2600: ["atari_2600", "dawn"],
  ATARI_5200: ["atari_5200", "dawn"],
  ATARI_7800: ["atari_7800", "dawn"],
  ATARI_JAGUAR: ["atari_jaguar", "coral"],
  ATARI_JAGUAR_CD: ["atari_jaguar", "coral"],
  ATARI_LYNX: ["atari_lynx", "slate"],
  BANDAI_WS: ["wonderswan", "stormy"],
  BANDAI_WSC: ["wonderswan_color", "mint"],
  COLECO_CV: ["arcade", "dawn"],
  FUJITSU_FMT: ["pc", "sunflower"],
  GCE_VECTREX: ["arcade", "obsidian"],
  MAGNAVOX_O2: ["arcade", "sunflower"],
  MATTEL_INT: ["intellivision", "coral"],
  MICROSOFT_X360: ["xbox360", "mint"],
  MICROSOFT_XBO: ["xbox", "mint"],
  MICROSOFT_XBOX: ["xbox", "mint"],
  MICROSOFT_XBS: ["xbox", "mint"],
  NEC_PCFX: ["px_fx", "breeze"],
  NEC_SGFX: ["pcengine", "breeze"],
  NEC_TG16: ["pcengine", "coral"],
  NEC_TGCD: ["pcengine_cd", "breeze"],
  NINTENDO_3DS: ["3ds", "coral"],
  NINTENDO_BS: ["snes", "wisteria"],
  NINTENDO_DSI: ["dsi", "breeze"],
  NINTENDO_FDS: ["fds", "coral"],
  NINTENDO_GB: ["gb", "stormy"],
  NINTENDO_GBA: ["gba", "wisteria"],
  NINTENDO_GBC: ["gbc", "sunflower"],
  NINTENDO_GCN: ["gcn", "wisteria"],
  NINTENDO_N3DS: ["3ds", "coral"],
  NINTENDO_N64: ["n64", "wisteria"],
  NINTENDO_N64DD: ["n64dd", "wisteria"],
  NINTENDO_NDS: ["nds", "breeze"],
  NINTENDO_NES: ["nes", "coral"],
  NINTENDO_NS2: ["switch", "coral"],
  NINTENDO_NSW: ["switch", "coral"],
  NINTENDO_SFT: ["snes", "wisteria"],
  NINTENDO_SNES: ["snes", "wisteria"],
  NINTENDO_VB: ["virtual_boy", "coral"],
  NINTENDO_WII: ["wii", "breeze"],
  NINTENDO_WIIU: ["wii_u", "breeze"],
  PANASONIC_3DO: ["3do", "dawn"],
  PHILIPS_CDI: ["arcade", "orchid"],
  SEGA_32X: ["sega_32x", "obsidian"],
  SEGA_32X_CD: ["megacd", "obsidian"],
  SEGA_CD: ["megacd", "obsidian"],
  SEGA_DC: ["dc", "dawn"],
  SEGA_GEN: ["genesis", "obsidian"],
  SEGA_GG: ["gamegear", "obsidian"],
  SEGA_SAT: ["sega_saturn", "obsidian"],
  SEGA_SG1000: ["sg_1000", "coral"],
  SEGA_SMS: ["sg_1000", "obsidian"],
  SNK_NG: ["neogeo", "sunflower"],
  SNK_NGCD: ["neogeo_cd", "sunflower"],
  SNK_NGP: ["neogeo_pocket", "stormy"],
  SNK_NGPC: ["neogeo_pocket_color", "mint"],
  SONY_PS2: ["ps2", "wisteria"],
  SONY_PS3: ["ps2", "slate"],
  SONY_PS4: ["ps2", "dawn"],
  SONY_PS5: ["ps2", "sunflower"],
  SONY_PSP: ["psp", "slate"],
  SONY_PSV: ["psvita", "slate"],
  SONY_PSX: ["ps", "stormy"],
  WATARA_SV: ["gb", "mint"],
};

export class ConsoleFolder {
  static render(id: string, style: string) {
    const pair = platforms[id];
    if (!pair) return;
    const [glyph, color] = pair;
    const node = document.createElement("div");
    node.className = style + " console-folder";
    node.style.backgroundImage = 'url("' + folders["./platforms/" + color + ".png"] + '")';
    node.innerHTML = glyphs["./platforms/" + glyph + ".svg"];
    return node;
  }
}
