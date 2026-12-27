import type { MenuEntry, MenuPage } from "@polymer-fe/theme-shell/menu";
import { Preferences, sorting } from "./preferences";
import type { Cocoon } from "./theme";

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
          ...sorting.map(({ value, label }): MenuEntry => ({
            kind: "action", label: (order.by === value ? "✓  " : "") + label,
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

  private grid(): MenuEntry[] {
    const p = this.prefs;
    return [
      { kind: "slider", label: "Grid rows", value: p.rows, min: 1, max: 5, step: 1, format: String,
        change: value => {
          const cue = value < p.rows ? "grid_zoom_in" : "grid_zoom_out";
          p.rows = value;
          this.changed("layout", cue);
        } },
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
    return { kind: "slider", label, min, max, step: 5, format: v => v + "%",
      value: Math.round(this.theme().number(key, fallback, min / 100, max / 100) * 100),
      change: value => this.set(key, value / 100) };
  }

  appearance(): MenuEntry[] {
    return [
      Settings.choice("Color mode", this.prefs.mode, { theme: "Theme", light: "Light", dark: "Dark", oled: "OLED", system: "System" },
        value => { this.prefs.mode = value; this.changed("appearance"); }),
      Settings.section("Icons & focus", () => this.icons()),
      Settings.section("Glass & surfaces", () => this.glass()),
      Settings.section("Hero artwork", () => this.hero()),
      Settings.section("Dock & hints", () => this.dock()),
      Settings.choice("Keyboard layout", this.prefs.keyboardLayout,
        { auto: "Auto", qwerty: "QWERTY", qwertz: "QWERTZ", azerty: "AZERTY" },
        value => { this.prefs.keyboardLayout = value; this.changed("save"); }),
      Settings.toggle("24-hour clock", this.prefs.clock24, value => { this.prefs.clock24 = value; this.changed("appearance"); }),
      { kind: "action", label: "Restore theme appearance", run: () => {
        this.prefs.mode = "theme";
        this.prefs.appearance = {};
        this.prefs.clock24 = false;
        this.changed("appearance");
      } },
    ];
  }

  private icons(): MenuEntry[] {
    return [
      Settings.choice("Focus ring", String(this.theme().settings.cursor_style ?? "ANIMATED"),
        { ANIMATED: "Animated", OUTLINED: "Outline", ALTERNATIVE_ANIMATED: "Animated corners", ALTERNATIVE: "Corners" },
        value => this.set("cursor_style", value)),
      this.percent("Ring thickness", "highlight_thickness", 1, 50),
      this.percent("Icon size", "icon_scale", 0.87, 50),
      this.percent("Corner radius", "icon_roundness", 4 / 23, 0, 50),
      this.percent("Unfocused size", "hover_scale", 1, 50),
    ];
  }

  private glass(): MenuEntry[] {
    const s = this.theme().settings;
    return [
      Settings.toggle("Glass surfaces", s.surface_material === "GLASS", value => this.set("surface_material", value ? "GLASS" : "SOLID")),
      Settings.toggle("Glass tiles", s.glass_on_tiles !== false, value => this.set("glass_on_tiles", value)),
      Settings.toggle("Highlights", s.glass_highlight !== false, value => this.set("glass_highlight", value)),
      { kind: "slider", label: "Blur", min: 0, max: 10, step: 1, value: this.theme().number("glass_blur", 8, 0, 10),
        format: String, change: value => this.set("glass_blur", value) },
      this.percent("Refraction", "glass_refraction", 0.7), this.percent("Rim light", "glass_rim_strength", 0.55),
      this.percent("Tint", "glass_tint", 0.25),
    ];
  }

  private hero(): MenuEntry[] {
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

  private dock(): MenuEntry[] {
    const s = this.theme().settings;
    return [
      Settings.toggle("Dock on top", s.dock_on_top === true, value => this.set("dock_on_top", value)),
      Settings.toggle("Show dock background", s.hide_dock_background !== true, value => this.set("hide_dock_background", !value)),
      Settings.choice("Icon shape", String(s.dock_icon_shape ?? "CIRCLE"),
        { CIRCLE: "Circle", SQUIRCLE: "Squircle", ROUNDED_SQUARE: "Rounded square", SQUARE: "Square" }, value => this.set("dock_icon_shape", value)),
      Settings.toggle("Corner hints", s.corner_hints !== false, value => this.set("corner_hints", value)),
    ];
  }
}
