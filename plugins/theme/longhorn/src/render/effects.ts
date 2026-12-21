import { Color } from "@polymer-fe/theme-shell/color";
import type { ThemeElement } from "../theme/model";
import type { Binder } from "./binding";

type Effect = { shader: string; values: Map<string, string> };

/** EmulationStation's built-in element shaders, drawn as CSS filters, borders and shadows. */
export class ShaderEffects {
  private effects: Effect[] = [];

  constructor(private elements: readonly ThemeElement[]) {
    this.resolve();
  }

  bind(binder: Binder) {
    this.resolve(binder);
  }

  private resolve(binder?: Binder) {
    this.effects = this.elements.flatMap(element => {
      const values = new Map<string, string>();
      element.properties.forEach((value, key) => values.set(key, String(value)));
      element.bindings.forEach((expression, key) => {
        if (binder) values.set(key, String(binder.value(expression, key === "enabled" ? "BOOLEAN" : "STRING", false, key)));
      });
      const enabled = values.get("enabled");
      if (enabled === "false" || enabled === "0") return [];
      const shader = (values.get("path") ?? "").split("/").pop()?.replace(/\.glsl$/i, "") ?? "";
      return [{ shader, values }];
    });
  }

  /** The last enabled shader that runs a GLSL file, which draws in place of the CSS approximations once it compiles. */
  program() {
    return [...this.effects].reverse().find(effect => /\.glsl$/i.test(effect.values.get("path") ?? "")) ?? null;
  }

  private static size(value: string | undefined, height: number) {
    const number = Number.parseFloat(value ?? "") || 0;
    return number < 1 ? number * height : number;
  }

  private static colorize(color: number) {
    const [r, g, b] = [color >>> 24, (color >>> 16) & 0xff, (color >>> 8) & 0xff].map(channel => channel / 255);
    const max = Math.max(r, g, b), min = Math.min(r, g, b);
    if (max === min) return `grayscale(1) brightness(${max})`;
    const delta = max - min;
    const hue = max === r ? ((g - b) / delta + 6) % 6 : max === g ? (b - r) / delta + 2 : (r - g) / delta + 4;
    return `grayscale(1) sepia(1) hue-rotate(${hue * 60 - 38}deg) saturate(${1 + delta * 4}) brightness(${max})`;
  }

  /** The CSS for an element `height` pixels tall. */
  css(height: number) {
    const filters: string[] = [], shadows: string[] = [];
    let radius = 0;
    for (const { shader, values } of this.effects) {
      const color = (name: string) => Color.css(Color.parse(values.get(name) ?? ""));
      if (shader === "grayscale") {
        const colorize = Color.parse(values.get("colorize") ?? "");
        filters.push(colorize ? ShaderEffects.colorize(colorize) : "grayscale(1)");
      } else if (shader === "blur") filters.push(`blur(${Number.parseFloat(values.get("blur") ?? "") || 3}px)`);
      else if (shader === "shadow") {
        const offset = Number.parseFloat(values.get("shadowOffset") ?? "") || 6;
        filters.push(`drop-shadow(${offset}px ${offset}px ${Number.parseFloat(values.get("blur") ?? "") || 3}px rgba(0, 0, 0, 0.5))`);
      } else if (shader === "border") {
        radius = ShaderEffects.size(values.get("cornerRadius"), height);
        const border = ShaderEffects.size(values.get("borderSize"), height);
        const outer = ShaderEffects.size(values.get("outerShadowSize"), height);
        const inner = ShaderEffects.size(values.get("innerShadowSize"), height);
        if (border) shadows.push(`0 0 0 ${border}px ${color("borderColor")}`);
        if (outer) shadows.push(`0 0 ${outer}px ${border + outer / 2}px ${color("outerShadowColor")}`);
        if (inner) shadows.push(`inset 0 0 ${inner}px ${inner / 2}px ${color("innerShadowColor")}`);
        const saturation = values.get("saturation");
        if (saturation !== undefined && Number.parseFloat(saturation) !== 1) filters.push(`saturate(${Number.parseFloat(saturation) || 0})`);
      }
    }
    return { filter: filters.join(" "), boxShadow: shadows.join(", "), borderRadius: radius ? `${radius}px` : "" };
  }
}
