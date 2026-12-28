import { Color } from "@polymer-fe/theme-shell/color";
import type { MenuLook } from "@polymer-fe/theme-shell/menu";
import { SilkStorage } from "./storage";
import { themeFolders } from "@polymer-fe/theme-shell/systems";

const platforms: Record<string, string> = {
  NINTENDO_3DS: "n3ds", NINTENDO_N3DS: "n3ds", NINTENDO_DSI: "ndsi", SEGA_GEN: "genesis",
  NEC_TG16: "tg16", NEC_TGCD: "tg-cd", PHILIPS_CDI: "cdimono1", MAGNAVOX_O2: "odyssey2",
};
const images = ["webp", "png", "jpg", "jpeg", "gif"];
export const accents: Record<string, string[]> = {
  Coral: ["#fa8dae", "#ff5c5c"], Dawn: ["#ffc097", "#ff8e30"], Sunflower: ["#ffda91", "#f4bd28"],
  Mint: ["#7dd87e", "#00cbbb"], Breeze: ["#8ecdfb", "#599fff"], Indigo: ["#8085fb", "#3547e5"],
  Wisteria: ["#9aa4ff", "#8044ff"], Orchid: ["#e4a2ff", "#dc57fa"], Slate: ["#d1d1d1", "#a2a7a9"],
  Stormy: ["#898f9c", "#545d68"], Obsidian: ["#404040", "#232323"],
};

type Manifest = {
  name?: string;
  theme_mode?: string;
  color_scheme?: Record<string, unknown>;
  wallpaper_main?: string;
  wallpaper_external?: string;
  settings?: Record<string, unknown>;
  sfx_volume?: number;
  music_volume?: number;
  music_playlist?: string;
  music_mode?: string;
  asset_refs?: { id: string; category: string }[];
};

export class Cocoon {
  private data: Manifest;
  private readonly soundtrack: Manifest;
  readonly musicPack?: string;
  readonly palette: Record<string, string>;
  readonly settings: Record<string, unknown>;
  readonly name: string;

  constructor(private storage: SilkStorage, overrides: Record<string, unknown> = {}, appearance = "theme") {
    this.data = JSON.parse(storage.source("theme.json") ?? "{}");
    this.name = this.data.name || "Silk";
    const colors: Manifest = JSON.parse(storage.assetSource("colors").source("theme.json") ?? "{}");
    const display: Manifest = JSON.parse(storage.assetSource("settings").source("theme.json") ?? "{}");
    const music = storage.assetSource("music");
    this.soundtrack = JSON.parse(music.source("theme.json") ?? "{}");
    this.musicPack = this.soundtrack.asset_refs?.find(ref => ref.category === "music")?.id
      ?? music.current?.resourceId.match(/^asset-(.+)$/)?.[1];
    const pack = this.musicPack && music.source("music/" + this.musicPack + "/.silk-music.json");
    if (pack) this.soundtrack.settings = { ...JSON.parse(pack).settings, ...this.soundtrack.settings };
    this.data.sfx_volume = JSON.parse(storage.assetSource("sounds").source("theme.json") ?? "{}").sfx_volume;
    this.data.color_scheme = colors.color_scheme;
    this.data.theme_mode = colors.theme_mode;
    this.settings = { ...display.settings, ...overrides };
    const mode = String(appearance === "theme" ? this.data.theme_mode ?? "LIGHT" : appearance).toUpperCase();
    const light = mode === "LIGHT" || (mode === "SYSTEM" && window.matchMedia?.("(prefers-color-scheme: light)").matches);
    this.palette = this.colors(!!light, mode === "OLED", appearance === "theme");
  }

  private colors(light: boolean, oled: boolean, themed: boolean) {
    const colors: Record<string, string> = {
      background_gradient_start: oled ? "#000000" : light ? "#efeff3" : "#24293f",
      background_gradient_end: oled ? "#000000" : light ? "#cfd0dc" : "#10111e",
      text_primary: light ? "#212121" : "#fafafa",
      text_secondary: light ? "#212121cc" : "#ffffffbf",
      tile_background: light ? "#fafafa" : "#353950",
      tile_border: light ? "#ffffff00" : "#ffffff24",
      drop_shadow: "#00000040", divider: light ? "#2121211a" : "#ffffff29",
      accent_gradient_start: "#7dd87e", accent_gradient_end: "#00cbbb", accent_glow: "#73d77daa",
    };
    for (const [key, value] of Object.entries(themed ? this.data.color_scheme ?? {} : {})) {
      if (typeof value !== "string" || !/^#[\da-f]{6}([\da-f]{2})?$/i.test(value)) continue;
      colors[key] = value.length === 9 ? "#" + value.slice(3) + value.slice(1, 3) : value;
    }
    const tile = themed && this.data.color_scheme?.tile_background && Color.alpha(Color.parse(colors.tile_background)) === 1
      ? colors.tile_background : undefined;
    colors.card_gradient_start ??= tile ?? (light ? "#fafafa" : "#383c55");
    colors.card_gradient_end ??= tile ?? (light ? "#f2f7f9" : "#24273b");
    const accent = accents[String(this.settings.accent)];
    if (accent) {
      [colors.accent_gradient_start, colors.accent_gradient_end] = accent;
      colors.selection_gradient_start = accent[0];
      colors.selection_gradient_end = accent[1];
      colors.accent_glow = accent[0] + "aa";
    }
    colors.selection_gradient_start ??= colors.accent_gradient_start;
    colors.selection_gradient_end ??= colors.accent_gradient_end;
    if (!this.data.color_scheme?.accent_glow) colors.accent_glow = colors.selection_gradient_start.slice(0, 7) + "aa";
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
    const value = key === "sfx_volume" ? this.data.sfx_volume : key === "music_volume" ? this.soundtrack.music_volume : this.settings[key];
    return typeof value === "number" ? Math.max(min, Math.min(max, value)) : fallback;
  }

  apply(node: HTMLElement) {
    node.toggleAttribute("data-pattern", !this.storage.current && this.palette.background_gradient_start === "#efeff3");
    for (const [key, color] of Object.entries(this.palette)) {
      if (/^[a-z_]+$/.test(key)) node.style.setProperty("--" + key, color);
    }
    node.toggleAttribute("data-tile-color", !!this.data.color_scheme?.tile_background);
    const style = node.style;
    const radius = this.number("icon_roundness", 4 / 23, 0, 0.5);
    style.setProperty("--radius", radius * 100 + "%");
    for (const [prefix, scale] of [["", this.number("icon_scale", 0.87, 0.5)], ["hover-", this.number("hover_scale", 1, 0.5)]] as const) {
      const inner = Math.max(0, radius - (1 - scale) / 2);
      style.setProperty("--" + prefix + "art", scale * 100 + "%");
      style.setProperty("--" + prefix + "radius-art", inner / scale * 100 + "%");
    }
    style.setProperty("--stroke", this.number("highlight_thickness", 1, 0.5) * 4 + "em");
    style.setProperty("--vignette", this.number("hero_vignette_size", 0.5, 0.3) * 100 + "%");
    const glass = String(this.settings.surface_material).toUpperCase() === "GLASS";
    if (glass) {
      node.setAttribute("data-glass", this.settings.glass_on_tiles === false ? "panel" : "tiles");
      style.setProperty("--blur", this.number("glass_blur", 8, 0, 10) * 3 + "px");
      style.setProperty("--tint", Color.css((Color.parse(this.palette.card_gradient_start) & 0xffffff00) | Math.round(this.number("glass_tint", 0.25) * 255)));
    }
    node.setAttribute("data-hero", String(this.settings.hero_display_style ?? "FULLSCREEN").toUpperCase());
    node.setAttribute("data-cursor", String(this.settings.cursor_style ?? "ANIMATED").toUpperCase());
    if (String(this.settings.hero_gradient_style).toUpperCase() === "BLACK_GRADIENT") node.setAttribute("data-shade", "");
  }

  static platform(id: string) {
    return platforms[id] ?? themeFolders[id] ?? id.toLowerCase();
  }

  asset(base: string, extensions = images) {
    const source = this.storage.assetSource(base);
    const path = extensions.map(ext => base + "." + ext).find(file => source.exists(file));
    return path && source.url(path);
  }

  music() {
    const data = this.soundtrack;
    const mode = String(data.music_mode ?? data.settings?.music_mode ?? "").toUpperCase();
    if (mode === "NONE" || mode === "OFF" || mode === "DISABLED") return [];
    const tracks = this.storage.tracks(this.musicPack);
    const playlist = String(data.music_playlist ?? data.settings?.music_playlist ?? "").split("||").filter(Boolean);
    const selected = playlist.flatMap(name => tracks.filter(url => decodeURIComponent(url.split("/").at(-1)!) === name.split("/").at(-1)));
    return selected.length ? selected : tracks;
  }

  wallpaper(external = false, still = false): string | undefined {
    const formats = still ? images : [...images, "mp4", "webm", "m4v"];
    const source = this.storage.assetSource(external ? "external" : "main");
    const data: Manifest = JSON.parse(source.source("theme.json") ?? "{}");
    const ref = external ? data.wallpaper_external : data.wallpaper_main;
    const paths = typeof ref === "string" && !/[:\\]|^\/|\.\./.test(ref) ? [ref.replace(/^\.\//, "")] : [];
    for (const path of [...paths, ...(external ? ["external", "top"] : ["main", "bottom"])]) {
      for (const file of ["wallpapers/" + path, path]) {
        if (formats.some(ext => file.toLowerCase().endsWith("." + ext)) && source.exists(file)) return source.url(file);
        const url = formats.map(ext => file + "." + ext).find(path => source.exists(path));
        if (url) return source.url(url);
      }
    }
    if (still && !external) return this.wallpaper(true, true);
    return undefined;
  }
}
