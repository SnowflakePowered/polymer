import { Color } from "@polymer-fe/theme-shell/color";
import type { MenuLook } from "@polymer-fe/theme-shell/menu";
import type { ThemeStorage } from "@polymer-fe/theme-shell/themes";
import { themeFolders } from "@polymer-fe/theme-shell/systems";

const platforms: Record<string, string> = {
  NINTENDO_3DS: "n3ds", NINTENDO_N3DS: "n3ds", NINTENDO_DSI: "ndsi", SEGA_GEN: "genesis",
  NEC_TG16: "tg16", NEC_TGCD: "tg-cd", PHILIPS_CDI: "cdimono1", MAGNAVOX_O2: "odyssey2",
};
const images = ["webp", "png", "jpg", "jpeg", "gif"];
type Manifest = {
  name?: string;
  theme_mode?: string;
  color_scheme?: Record<string, unknown>;
  wallpaper_main?: string;
  wallpaper_external?: string;
  settings?: Record<string, unknown>;
  sfx_volume?: number;
};

export class Cocoon {
  private data: Manifest;
  readonly palette: Record<string, string>;
  readonly settings: Record<string, unknown>;
  readonly name: string;

  constructor(private storage: ThemeStorage, overrides: Record<string, unknown> = {}, appearance = "theme") {
    this.data = JSON.parse(storage.source("theme.json") ?? "{}");
    this.name = this.data.name || "Silk";
    this.settings = { ...this.data.settings, ...overrides };
    const mode = String(appearance === "theme" ? this.data.theme_mode : appearance).toUpperCase();
    const light = mode === "LIGHT" || (mode === "SYSTEM" && window.matchMedia?.("(prefers-color-scheme: light)").matches);
    this.palette = this.colors(!!light, mode === "OLED", appearance === "theme");
  }

  private colors(light: boolean, oled: boolean, themed: boolean) {
    const colors: Record<string, string> = {
      background_gradient_start: oled ? "#000000" : light ? "#f4f7ff" : "#24293f",
      background_gradient_end: oled ? "#000000" : light ? "#dce6f7" : "#10111e",
      text_primary: light ? "#20233d" : "#f8f8ff",
      text_secondary: light ? "#535d79" : "#b7bed8",
      tile_background: light ? "#ffffff" : "#353950",
      tile_border: light ? "#cbd3e7" : "#ffffff24",
      drop_shadow: "#080d2438", divider: light ? "#bfc8dd" : "#ffffff29",
      accent_gradient_start: light ? "#4d6ccb" : "#71e5db",
      accent_gradient_end: light ? "#9754bc" : "#b1a2ff",
      accent_glow: "#8bafff55",
    };
    for (const [key, value] of Object.entries(themed ? this.data.color_scheme ?? {} : {})) {
      if (typeof value !== "string" || !/^#[\da-f]{6}([\da-f]{2})?$/i.test(value)) continue;
      colors[key] = value.length === 9 ? "#" + value.slice(3) + value.slice(1, 3) : value;
    }
    const tile = themed && this.data.color_scheme?.tile_background && Color.alpha(Color.parse(colors.tile_background)) === 1
      ? colors.tile_background : undefined;
    colors.card_gradient_start ??= tile ?? (light ? "#ffffff" : "#383c55");
    colors.card_gradient_end ??= tile ?? (light ? "#ecf0fc" : "#24273b");
    colors.selection_gradient_start ??= colors.accent_gradient_start;
    colors.selection_gradient_end ??= colors.accent_gradient_end;
    return colors;
  }

  menu(): MenuLook {
    const c = this.palette;
    const brightness = [c.selection_gradient_start, c.selection_gradient_end].map(color =>
      color.slice(1, 7).match(/../g)!.reduce((total, pair, i) => total + parseInt(pair, 16) * [0.299, 0.587, 0.114][i], 0));
    return {
      background: Color.parse(c.card_gradient_start), separator: Color.parse(c.divider),
      title: { color: Color.parse(c.text_primary) }, text: { color: Color.parse(c.text_primary) },
      footer: { color: Color.parse(c.text_secondary) }, selected: brightness[0] + brightness[1] > 280 ? 0x10111eff : 0xffffffff,
      selector: Color.parse(c.selection_gradient_start), selectorEnd: Color.parse(c.selection_gradient_end),
    };
  }

  number(key: string, fallback: number, min = 0, max = 1) {
    const value = key === "sfx_volume" ? this.data.sfx_volume : this.settings[key];
    return typeof value === "number" ? Math.max(min, Math.min(max, value)) : fallback;
  }

  apply(node: HTMLElement) {
    for (const [key, color] of Object.entries(this.palette)) {
      if (/^[a-z_]+$/.test(key)) node.style.setProperty("--" + key, color);
    }
    const style = node.style;
    style.setProperty("--radius", this.number("icon_roundness", 4 / 23, 0, 0.5) * 100 + "%");
    style.setProperty("--scale", String(this.number("hover_scale", 1, 0.5)));
    style.setProperty("--art", this.number("icon_scale", 0.87, 0.5) * 100 + "%");
    style.setProperty("--stroke", this.number("highlight_thickness", 1, 0.5) * 4 + "em");
    style.setProperty("--vignette", this.number("hero_vignette_size", 0.5, 0.3) * 100 + "%");
    const glass = String(this.settings.surface_material).toUpperCase() === "GLASS";
    if (glass) {
      node.setAttribute("data-glass", this.settings.glass_on_tiles === false ? "panel" : "tiles");
      style.setProperty("--blur", this.number("glass_blur", 8, 0, 10) * 3 + "px");
      style.setProperty("--tint", String(this.number("glass_tint", 0.25)));
    }
    node.setAttribute("data-hero", String(this.settings.hero_display_style ?? "FULLSCREEN").toUpperCase());
    node.setAttribute("data-cursor", String(this.settings.cursor_style ?? "ANIMATED").toUpperCase());
    if (String(this.settings.hero_gradient_style).toUpperCase() === "BLACK_GRADIENT") node.setAttribute("data-shade", "");
  }

  static platform(id: string) {
    return platforms[id] ?? themeFolders[id] ?? id.toLowerCase();
  }

  asset(base: string, extensions = images) {
    const path = extensions.map(ext => base + "." + ext).find(file => this.storage.exists(file));
    return path && this.storage.url(path);
  }

  wallpaper(external = false) {
    const ref = external ? this.data.wallpaper_external : this.data.wallpaper_main;
    const paths = typeof ref === "string" && !/[:\\]|^\/|\.\./.test(ref) ? [ref.replace(/^\.\//, "")] : [];
    for (const path of [...paths, ...(external ? ["external", "top"] : ["main", "bottom"])]) {
      for (const file of ["wallpapers/" + path, path]) {
        if (/\.(webp|png|jpe?g|gif)$/i.test(file) && this.storage.exists(file)) return this.storage.url(file);
        const url = this.asset(file);
        if (url) return url;
      }
    }
  }
}
