import { Color as CssColor } from "@polymer-fe/theme-shell/color";

type Rgba = [number, number, number, number];

export class Color extends String {
  readonly r: number;
  readonly g: number;
  readonly b: number;
  readonly a: number;

  constructor(value: string) {
    super(value);
    const [r, g, b, a] = Color.parse(value);
    this.r = r / 255;
    this.g = g / 255;
    this.b = b / 255;
    this.a = a;
  }

  static css(value: unknown) {
    const text = String(value ?? "").trim();
    return /^#[0-9a-f]{8}$/i.test(text) ? `#${text.slice(3)}${text.slice(1, 3)}` : text || "#000000";
  }

  static parse(value: unknown): Rgba {
    const text = Color.css(value);
    const functional = /^rgba?\(([^)]*)\)$/i.exec(text);
    if (functional) {
      const [r = 0, g = 0, b = 0, a = 1] = functional[1].split(",").map(Number);
      return [r, g, b, a];
    }
    const full = /^#[a-f\d]{3}$/i.test(text) ? text.replace(/[a-f\d]/gi, "$&$&") : text;
    const packed = CssColor.parse(full.toLowerCase());
    return [packed >>> 24, packed >>> 16 & 255, packed >>> 8 & 255, CssColor.alpha(packed)];
  }

  static rgba(r: number, g: number, b: number, a = 1) {
    const scale = (channel: number) => Math.round(Math.min(1, Math.max(0, channel)) * 255);
    return `rgba(${scale(r)},${scale(g)},${scale(b)},${Math.min(1, Math.max(0, a))})`;
  }

  static hsla(h: number, s: number, l: number, a: number) {
    const amplitude = s * Math.min(l, 1 - l);
    const channel = (n: number) => {
      const k = (n + h * 12) % 12;
      return l - amplitude * Math.max(-1, Math.min(k - 3, 9 - k, 1));
    };
    return new Color(Color.rgba(channel(0), channel(8), channel(4), a));
  }

  static scale(value: unknown, factor: number) {
    const [r, g, b, a] = Color.parse(value);
    const peak = Math.max(r, g, b);
    if (!(factor > 0) || !peak) return String(value);
    const level = Math.floor(peak * 257 * factor) / 65535;
    if (level <= 1) return Color.rgba(r * factor / 255, g * factor / 255, b * factor / 255, a);
    const range = peak - Math.min(r, g, b);
    const saturation = Math.max(0, range / peak - (level - 1));
    if (!saturation) return Color.rgba(1, 1, 1, a);
    const sector = peak === r ? (g - b) / range : peak === g ? 2 + (b - r) / range : 4 + (r - g) / range;
    const hue = Math.round((sector < 0 ? sector + 6 : sector) * 6000) / 36000;
    return String(Color.hsla(hue, 1, 1 - saturation / 2, a));
  }

  static mix(from: unknown, to: unknown, progress: number) {
    const start = Color.parse(from), end = Color.parse(to);
    const channel = (index: number) => (start[index] + (end[index] - start[index]) * progress) / (index === 3 ? 1 : 255);
    return Color.rgba(channel(0), channel(1), channel(2), channel(3));
  }

  static tint(base: unknown, tint: unknown) {
    const over = Color.parse(tint);
    return Color.mix(base, Color.rgba(over[0] / 255, over[1] / 255, over[2] / 255, 1), over[3]);
  }
}
