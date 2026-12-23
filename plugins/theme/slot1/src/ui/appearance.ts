import type { ColorMode } from "../app/shell";

export const PALETTES = {
  Default: ["#ffffff", "#000000", "#20d897", "#00cdf9", "#fdca40", "#ee474f"],
  Ember: ["#ff5f5f", "#8e3a3a", "#ff5f5f", "#ffecec", "#240d0d", "#ee474f"],
  Forest: ["#7bd88f", "#13402a", "#7bd88f", "#effaf1", "#111e14", "#ee474f"],
  Grape: ["#b48cff", "#2b1b4d", "#b48cff", "#f6f1ff", "#191424", "#ee474f"],
  Monochrome: ["#d9d9d9", "#1a1a1a", "#d9d9d9", "#fafafa", "#1e1e1e", "#ee474f"],
  Ocean: ["#4cc9f0", "#133a63", "#4cc9f0", "#eaf9fd", "#0b1c22", "#ee474f"],
  OLED: ["#000000", "#222121", "#20d897", "#ededed", "#40d1fa", "#ee474f"],
  Pastel: ["#f7f1ec", "#4a4254", "#70c9a3", "#8cc2db", "#f2c980", "#ed8c87"],
  Sepia: ["#f0e5d0", "#3c2d21", "#71964d", "#478a96", "#daa432", "#c4533e"],
  Sunset: ["#ff8a4c", "#7a2b6b", "#ff8a4c", "#fff1ea", "#24130b", "#ee474f"],
} as const;
export type PaletteName = keyof typeof PALETTES;

const SHAPES = {
  Dots: '<circle cx="24" cy="24" r="5.5"/>',
  Squares: '<rect x="18.5" y="18.5" width="11" height="11"/>',
  Diamonds: '<path d="M24 16.5 31.5 24 24 31.5 16.5 24z"/>',
  Triangles: '<path d="M24 17.5 31 30H17z"/>',
  Crosses: '<path d="M22 16h4v6h6v4h-6v6h-4v-6h-6v-4h6z"/>',
  Rings: '<circle cx="24" cy="24" r="5.5" fill="none" stroke="currentColor" stroke-width="2.5"/>',
  Hexagons: '<path d="M24 17.5 29.6 20.75v6.5L24 30.5l-5.6-3.25v-6.5z"/>',
  Stripes: '<path d="M-6 6 6-6M0 48 48 0M42 54 54 42" stroke="currentColor" stroke-width="6"/>',
  Checkerboard: '<path d="M0 0h24v24H0zM24 24h24v24H24z" opacity=".35"/>',
  Grid: '<path d="M0 .75h48M.75 0v48" stroke="currentColor" stroke-width="1.5"/>',
} as const;
export type PatternName = keyof typeof SHAPES;
export const PATTERNS = Object.keys(SHAPES) as PatternName[];

const PLATFORM_COLORS: Readonly<Record<string, string>> = {
  ATARI_2600: "#c8581a", ATARI_5200: "#2867b2", ATARI_JAGUAR: "#b3121d", ATARI_LYNX: "#c97f00", BANDAI_WS: "#3f8683", BANDAI_WSC: "#d6568a",
  COLECO_CV: "#3f6ab0", NEC_SGFX: "#4f8a5b", NEC_TG16: "#e0701a", NEC_TGCD: "#d5532a", NINTENDO_3DS: "#c8102e", NINTENDO_FDS: "#a5281f",
  NINTENDO_GB: "#7d8f2e", NINTENDO_GBA: "#3f82c4", NINTENDO_GBC: "#dd9a12", NINTENDO_GCN: "#5b529f", NINTENDO_N64: "#1b7f43", NINTENDO_N64DD: "#1b7f43",
  NINTENDO_NDS: "#5f7a92", NINTENDO_NES: "#c4161c", NINTENDO_SNES: "#6b57a8", NINTENDO_WII: "#1fa2d6", NINTENDO_WIIU: "#0095c8", SEGA_32X: "#c79a1b",
  SEGA_32X_CD: "#c79a1b", SEGA_CD: "#3f6fb0", SEGA_DC: "#e8731a", SEGA_GEN: "#2b5aa0", SEGA_GG: "#128a96", SEGA_SAT: "#4a5fb5", SEGA_SG1000: "#2f78bd",
  SEGA_SMS: "#c8323c", SNK_NG: "#c19a2e", SNK_NGP: "#55779b", SNK_NGPC: "#e07a3a", SONY_PS2: "#2b50b8", SONY_PS3: "#5d6b80", SONY_PSP: "#5f7f9f", SONY_PSX: "#2f8f8b",
};

/** How many tiles the pattern image spans, since SVG backgrounds are drawn once rather than repeated. */
const TILES = [160, 120] as const;
const BASE83 = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz#$%*+,-.:;=?@[]^_{|}~";
const LIGHT: readonly PaletteName[] = ["Default", "Pastel", "Sepia"];

export type GradientSource = "palette" | "platform" | "art";
export type AppearanceSettings = {
  palette: PaletteName;
  pattern: PatternName;
  gradient: GradientSource;
  flip: boolean;
  scale: number;
  speed: number;
  battery: boolean;
  hours24: boolean;
  seconds: boolean;
};
/** What the background gradient can follow besides the palette. */
export type GradientSubject = { platform?: string | null; blurhash?: string };
export type ChromeTones = { surface: string; divider: string; title: string; body: string; accent: string };

/** Socket's appearance tweaks, as the CSS variables and dialog tones they put on Slot1. */
export class Appearance {
  static readonly defaults: AppearanceSettings = {
    palette: "Default", pattern: "Dots", gradient: "palette", flip: false, scale: 1, speed: 0, battery: true, hours24: false, seconds: false,
  };

  static readonly variables = [
    "--sk-ink", "--sk-muted", "--sk-panel", "--sk-chip", "--sk-surface", "--sk-title", "--sk-glass", "--sk-glass-strong", "--sk-dim", "--sk-icon",
    "--sk-placeholder", "--sk-glyph", "--sk-red", "--sk-green", "--sk-cyan", "--sk-yellow", "--sk-pill", "--sk-pill-ink", "--sk-step",
    "--sk-bg-top", "--sk-bg-bottom", "--sk-pattern", "--sk-pattern-size", "--sk-tile", "--sk-scroll",
  ];

  constructor(private readonly settings: AppearanceSettings, private readonly mode: ColorMode) {}

  /** The CSS variables to set on the root element; any of `variables` missing here keeps the stylesheet's value. */
  style(subject: GradientSubject): Record<string, string> {
    const style = { ...this.surfaces() };
    const [top, bottom, dot] = this.backdrop(subject, style);
    const tile = 0.95 * this.settings.scale;
    style["--sk-bg-top"] = this.settings.flip ? bottom : top;
    style["--sk-bg-bottom"] = this.settings.flip ? top : bottom;
    style["--sk-pattern"] = Appearance.pattern(this.settings.pattern, dot);
    style["--sk-tile"] = `${tile}rem`;
    style["--sk-pattern-size"] = `${tile * TILES[0]}rem ${tile * TILES[1]}rem`;
    style["--sk-scroll"] = this.settings.speed > 0 ? `${8 / this.settings.speed}s` : "0s";
    return style;
  }

  /** The tones of Polymer's own dialogs under this palette. */
  chrome(): ChromeTones {
    const [a, b, , d, e] = PALETTES[this.settings.palette];
    if (this.family() === "oled") return { surface: Appearance.mix(a, b, 0.4), divider: b, title: d, body: Appearance.mix(d, a, 0.25), accent: e };
    if (this.family() === "colored") return { surface: d, divider: Appearance.mix(d, a, 0.3), title: e, body: b, accent: a };
    if (this.mode === "dark") return { surface: "#202227", divider: "#2b2c33", title: "#e4e7ed", body: "#cccfd6", accent: "#40d1fa" };
    if (this.settings.palette === "Default") return { surface: "#f3f3f3", divider: "#dcdcdc", title: "#1d1d1f", body: "#6f6f73", accent: "#12c6ef" };
    return { surface: Appearance.mix(a, b, 0.05), divider: Appearance.mix(a, b, 0.14), title: b, body: Appearance.mix(b, a, 0.35), accent: d };
  }

  private family(): "light" | "colored" | "oled" {
    return this.settings.palette === "OLED" ? "oled" : LIGHT.includes(this.settings.palette) ? "light" : "colored";
  }

  private surfaces(): Record<string, string> {
    const [a, b, c, d, e, f] = PALETTES[this.settings.palette];
    const mix = Appearance.mix;
    if (this.family() === "oled") return {
      "--sk-ink": d, "--sk-muted": mix(d, a, 0.4), "--sk-panel": mix(a, b, 0.3), "--sk-chip": mix(a, b, 0.6), "--sk-surface": a, "--sk-title": b,
      "--sk-glass": `${mix(a, b, 0.6)}e0`, "--sk-glass-strong": `${mix(a, b, 0.6)}eb`, "--sk-dim": mix(d, a, 0.45), "--sk-icon": d, "--sk-placeholder": mix(d, a, 0.4),
      "--sk-glyph": "none", "--sk-green": c, "--sk-cyan": e, "--sk-red": f, "--sk-pill": a, "--sk-pill-ink": d,
    };
    if (this.family() === "colored") return {
      "--sk-ink": e, "--sk-muted": b, "--sk-panel": mix(d, a, 0.15), "--sk-chip": d, "--sk-surface": d, "--sk-title": mix(d, a, 0.3),
      "--sk-glass": `${d}e0`, "--sk-glass-strong": `${d}eb`, "--sk-dim": mix(d, a, 0.35), "--sk-icon": b, "--sk-placeholder": b,
      "--sk-glyph": "invert(1)", "--sk-green": c, "--sk-cyan": a, "--sk-red": f, "--sk-pill": d, "--sk-pill-ink": e, "--sk-step": e,
    };
    if (this.settings.palette === "Default") return {};
    const accents = { "--sk-green": c, "--sk-cyan": d, "--sk-yellow": e, "--sk-red": f };
    if (this.mode === "dark") return accents;
    return {
      ...accents, "--sk-ink": b, "--sk-muted": mix(b, a, 0.35), "--sk-panel": mix(a, b, 0.08), "--sk-chip": a, "--sk-surface": mix(a, b, 0.05),
      "--sk-title": mix(a, b, 0.14), "--sk-glass": `${a}e0`, "--sk-glass-strong": `${a}eb`, "--sk-dim": mix(b, a, 0.3), "--sk-icon": mix(b, a, 0.25),
      "--sk-placeholder": mix(b, a, 0.45), "--sk-pill": b, "--sk-pill-ink": a,
    };
  }

  /** The gradient's top and bottom colors and the pattern's color. */
  private backdrop(subject: GradientSubject, style: Record<string, string>): [string, string, string] {
    const mix = Appearance.mix;
    const tinted = this.settings.gradient === "platform" ? PLATFORM_COLORS[subject.platform ?? ""]
      : this.settings.gradient === "art" ? Appearance.average(subject.blurhash) : undefined;
    if (tinted) return [mix(tinted, "#000000", 0.6), tinted, `${mix(tinted, "#ffffff", 0.45)}b0`];
    const [a, b, , d, e] = PALETTES[this.settings.palette];
    if (this.family() === "oled") return [a, a, b];
    if (this.family() === "colored") return [e, a, `${mix(a, d, 0.5)}c0`];
    if (this.mode === "dark") return ["#535761", "#2e3036", "#1b1c21eb"];
    return [mix(a, b, 0.2), mix(a, b, 0.34), `${style["--sk-chip"] ?? a}eb`];
  }

  private static pattern(name: PatternName, color: string): string {
    const opacity = color.length > 7 ? (parseInt(color.slice(7), 16) / 255).toFixed(2) : "1";
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${48 * TILES[0]}" height="${48 * TILES[1]}"><defs><pattern id="tile" width="48" height="48" patternUnits="userSpaceOnUse">`
      + `<g color="${color.slice(0, 7)}" fill="currentColor" opacity="${opacity}">${SHAPES[name]}</g></pattern></defs><rect width="100%" height="100%" fill="url(#tile)"/></svg>`;
    return `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
  }

  /** The average color a blurhash encodes, or undefined without one. */
  private static average(hash: string | undefined): string | undefined {
    if (!hash || hash.length < 6) return undefined;
    let value = 0;
    for (const char of hash.slice(2, 6)) value = value * 83 + BASE83.indexOf(char);
    return `#${value.toString(16).padStart(6, "0")}`;
  }

  /** `from` moved `amount` of the way to `to`, both as #rrggbb. */
  static mix(from: string, to: string, amount: number): string {
    const channel = (color: string, index: number) => parseInt(color.slice(1 + index * 2, 3 + index * 2), 16);
    return `#${[0, 1, 2].map(index => Math.round(channel(from, index) + (channel(to, index) - channel(from, index)) * amount).toString(16).padStart(2, "0")).join("")}`;
  }
}
