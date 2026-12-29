import { android } from "@polymer-fe/frontend/platform";
import type { MenuEntry, MenuPage } from "@polymer-fe/theme-shell/menu";
import { Preferences, sorting } from "./preferences";
import { accents, type Cocoon } from "./theme";

export type Change = "layout" | "appearance" | "library" | "sort" | "save";

export class Settings {
  constructor(private prefs: Preferences, private theme: () => Cocoon, private changed: (change: Change, cue?: string) => void) {}

  static choice(label: string, value: string, options: Record<string, string>, change: (value: string) => void): MenuEntry {
    return { kind: "choice", label, value, choices: Object.entries(options).map(([value, label]) => ({ value, label })), change };
  }

  static toggle(label: string, value: boolean, change: (value: boolean) => void): MenuEntry {
    return Settings.choice(label, String(value), { true: "On", false: "Off" }, value => change(value === "true"));
  }

  static section(label: string, entries: () => MenuEntry[]): MenuEntry {
    return { kind: "submenu", label, open: () => ({ title: label, get entries() { return entries(); } }) };
  }

  sort(id: string): MenuPage {
    const order = this.prefs.order(id);
    const apply = () => this.changed("sort");
    return {
      title: "Sort by",
      get entries(): MenuEntry[] {
        return [
          ...sorting.map(({ value, label }): MenuEntry & { checked: boolean } => ({
            kind: "action", label, checked: order.by === value,
            run: () => { order.by = value; order.reverse = false; apply(); },
          })),
          Settings.toggle("Reverse order", order.reverse, value => { order.reverse = value; apply(); }),
          ...(id === "home" ? [Settings.toggle("Folders last", order.foldersLast, value => { order.foldersLast = value; apply(); })] : []),
        ];
      },
    };
  }

  layout(): MenuEntry[] {
    const p = this.prefs;
    const set = (key: "view" | "labels" | "paging" | "presentation") => (value: string) => {
      p[key] = value;
      this.changed("layout");
    };
    return [
      Settings.toggle("Show Pods on Home", p.pods, value => { p.pods = value; this.changed("library"); }),
      Settings.choice("Home view", p.view, { grid: "Grid", cover: "Cover Flow", carousel: "Carousel", docket: "Docket" }, set("view")),
      ...(p.view === "grid" ? this.grid() : []),
      Settings.choice("One-row labels", p.labels, { show: "Show", hide: "Hide" }, set("labels")),
      Settings.toggle("Show console names", p.showTitles, value => { p.showTitles = value; this.changed("layout"); }),
      Settings.choice("Screen layout", p.presentation, { auto: "Automatic", split: "Split hero", wallpaper: "Wallpaper",
        hero: "Hero as wallpaper", stacked: "Dual · Stacked", beside: "Dual · Side by side" }, set("presentation")),
      { kind: "choice", label: "Hero split", value: String(p.splitPercent),
        choices: [0, 35, 40, 45, 50, 55, 60, 65, 70].map(value => ({ value: String(value), label: value ? value + "%" : "Automatic" })),
        change: value => { p.splitPercent = Number(value); this.changed("layout"); } },
    ];
  }

  zoom(delta: number) {
    if (this.prefs.view !== "grid") return;
    const rows = Math.max(1, Math.min(5, this.prefs.rows + delta));
    if (rows === this.prefs.rows) return;
    this.prefs.rows = rows;
    this.changed("layout", delta > 0 ? "grid_zoom_in" : "grid_zoom_out");
  }

  private grid(): MenuEntry[] {
    const p = this.prefs;
    return [
      { kind: "slider", label: "Grid rows", value: p.rows, min: 1, max: 5, step: 1, format: String,
        change: value => this.zoom(value - p.rows) },
      { kind: "slider", label: "Grid columns", value: p.columns, min: 0, max: 12, step: 1,
        format: value => value ? String(value) : "Auto", change: value => { p.columns = value; this.changed("layout"); } },
      Settings.choice("Grid navigation", p.paging, { scroll: "Continuous", page: "Pages" },
        value => { p.paging = value; this.changed("layout"); }),
    ];
  }

  private set(key: string, value: string | number | boolean) {
    this.prefs.appearance[key] = value;
    this.changed("appearance");
  }

  private percent(label: string, key: string, fallback: number, min = 0, max = 100): MenuEntry {
    const ratio = this.theme().number(key, fallback, min / 100, max / 100);
    const normalized = (ratio * 100 - min) / (max - min);
    const step = key === "highlight_thickness" ? 10 : 1;
    return { kind: "slider", label, min: 0, max: 100, step, format: v => v + "%",
      value: Math.round(normalized * 100 / step) * step,
      change: value => this.set(key, (min + value * (max - min) / 100) / 100) };
  }

  appearance(): MenuEntry[] {
    const settings = this.theme().settings;
    return [
      Settings.choice("Accent color", String(settings.accent ?? "Mint"), Object.fromEntries(Object.keys(accents).map(key => [key, key])),
        value => this.set("accent", value)),
      Settings.choice("Surface material", String(settings.surface_material ?? "SOLID"), { SOLID: "Solid", GLASS: "Glass" },
        value => this.set("surface_material", value)),
      Settings.choice("Icon style", String(settings.icon_style ?? "COLORED"), { COLORED: "Colored", ACCENT: "Accent", FLAT: "Flat" },
        value => this.set("icon_style", value)),
      Settings.choice("Color mode", this.prefs.mode, { theme: "Theme", light: "Light", dark: "Dark", oled: "OLED", system: "System" },
        value => { this.prefs.mode = value; this.changed("appearance"); }),
      Settings.section("Icons & focus", () => this.icons()),
      Settings.section("Glass & surfaces", () => this.glass()),
      Settings.section("Hero artwork", () => this.hero()),
      Settings.section("Dock & hints", () => this.dock()),
      Settings.choice("Keyboard layout", this.prefs.keyboardLayout,
        { auto: "Auto", qwerty: "QWERTY", qwertz: "QWERTZ", azerty: "AZERTY" },
        value => { this.prefs.keyboardLayout = value; this.changed("save"); }),
      ...(android ? [Settings.toggle("Navigation haptics", this.prefs.navigationHaptics, value => {
        this.prefs.navigationHaptics = value;
        this.changed("save");
      })] : []),
      Settings.toggle("24-hour clock", this.prefs.clock24, value => { this.prefs.clock24 = value; this.changed("appearance"); }),
      { kind: "action", label: "Restore theme appearance", run: () => {
        this.prefs.mode = "theme";
        this.prefs.appearance = {};
        this.prefs.clock24 = false;
        this.changed("appearance");
      } },
    ];
  }

  animation(): MenuEntry[] {
    return [
      Settings.choice("Animation speed", String(this.theme().settings.animation_speed ?? "FAST"),
        { NONE: "None (Instant)", SNAPPY: "Fast", FAST: "Default", NORMAL: "Slow" },
        value => this.set("animation_speed", value)),
      Settings.choice("Focus ring", String(this.theme().settings.cursor_style ?? "ANIMATED"),
        { ANIMATED: "Animated", OUTLINED: "Outline", ALTERNATIVE_ANIMATED: "Animated corners", ALTERNATIVE: "Corners" },
        value => this.set("cursor_style", value)),
      this.percent("Ring thickness", "highlight_thickness", 1, 50),
    ];
  }

  icons(): MenuEntry[] {
    return [
      this.percent("Icon art size", "icon_scale", 0.87, 50),
      this.percent("Hovered icon art size", "hover_scale", 1, 50),
      this.percent("Border radius", "icon_roundness", 4 / 23, 0, 50),
      this.percent("Ring thickness", "highlight_thickness", 1, 50),
      { kind: "action", label: "Reset icon settings", run: () => {
        for (const key of ["icon_scale", "hover_scale", "icon_roundness", "highlight_thickness"]) delete this.prefs.appearance[key];
        this.changed("appearance");
      } },
    ];
  }

  private glass(): MenuEntry[] {
    const s = this.theme().settings;
    return [
      Settings.toggle("Glass tiles", s.glass_on_tiles !== false, value => this.set("glass_on_tiles", value)),
      Settings.toggle("Highlights", s.glass_highlight !== false, value => this.set("glass_highlight", value)),
      { kind: "slider", label: "Blur", min: 0, max: 10, step: 0.1, value: this.theme().number("glass_blur", 8, 0, 10),
        format: value => value.toFixed(1), change: value => this.set("glass_blur", value) },
      this.percent("Refraction", "glass_refraction", 0.7), this.percent("Rim light", "glass_rim_strength", 0.55),
      this.percent("Tint", "glass_tint", 0.25),
    ];
  }

  hero(): MenuEntry[] {
    const s = this.theme().settings;
    return [
      Settings.choice("Display", String(s.hero_display_style ?? "FULLSCREEN"), { FULLSCREEN: "Full", VIGNETTE: "Vignette", NONE: "Off" },
        value => this.set("hero_display_style", value)),
      Settings.toggle("Dark gradient", s.hero_gradient_style === "BLACK_GRADIENT",
        value => this.set("hero_gradient_style", value ? "BLACK_GRADIENT" : "NONE")),
      this.percent("Vignette size", "hero_vignette_size", 0.5, 30),
      this.percent("Game logo", "hero_logo_scale", 0.6, 10), this.percent("Folder logo", "hero_folder_logo_scale", 0.6, 10),
    ];
  }

  dock(): MenuEntry[] {
    const s = this.theme().settings;
    return [
      { kind: "slider", label: "Number of icons on dock", value: this.theme().number("dock_icon_count", 5, 1, 5),
        min: 1, max: 5, step: 1, format: String, change: value => this.set("dock_icon_count", value) },
      Settings.toggle("Dock on top", s.dock_on_top === true, value => this.set("dock_on_top", value)),
      Settings.toggle("Show dock background", s.hide_dock_background !== true, value => this.set("hide_dock_background", !value)),
      Settings.choice("Icon shape", String(s.dock_icon_shape ?? "CIRCLE"),
        { CIRCLE: "Circle", SQUIRCLE: "Squircle", ROUNDED_SQUARE: "Rounded square", SQUARE: "Square" }, value => this.set("dock_icon_shape", value)),
      Settings.toggle("Corner hints", s.corner_hints !== false, value => this.set("corner_hints", value)),
    ];
  }
}
