type Rgba = [number, number, number, number];

const NAMED: Readonly<Record<string, string>> = {
  transparent: "#00000000", black: "#000000", white: "#ffffff", red: "#ff0000", green: "#008000", blue: "#0000ff",
  yellow: "#ffff00", gray: "#808080", grey: "#808080", lightgray: "#d3d3d3", darkgray: "#a9a9a9", orange: "#ffa500",
};

export class Color {
  static css(value: unknown) {
    const text = String(value ?? "").trim();
    return /^#[0-9a-f]{8}$/i.test(text) ? `#${text.slice(3)}${text.slice(1, 3)}` : text || "#000000";
  }

  static parse(value: unknown): Rgba {
    const text = NAMED[String(value).toLowerCase()] ?? Color.css(value);
    const functional = /^rgba?\(([^)]*)\)$/i.exec(text);
    if (functional) {
      const [r = 0, g = 0, b = 0, a = 1] = functional[1].split(",").map(Number);
      return [r, g, b, a];
    }
    const hex = text.slice(1);
    const full = hex.length === 3 ? [...hex].map(digit => digit + digit).join("") : hex;
    const channel = (index: number) => Number.parseInt(full.slice(index, index + 2), 16) || 0;
    return [channel(0), channel(2), channel(4), full.length === 8 ? channel(6) / 255 : 1];
  }

  static rgba(r: number, g: number, b: number, a = 1) {
    const scale = (channel: number) => Math.round(Math.min(1, Math.max(0, channel)) * 255);
    return `rgba(${scale(r)},${scale(g)},${scale(b)},${Math.min(1, Math.max(0, a))})`;
  }

  static scale(value: unknown, factor: number) {
    const [r, g, b, a] = Color.parse(value);
    return Color.rgba(r * factor / 255, g * factor / 255, b * factor / 255, a);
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
