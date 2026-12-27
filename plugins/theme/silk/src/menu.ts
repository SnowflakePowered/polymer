import type { InputAction } from "@polymer-fe/frontend/navigation";
import { ThemeMix } from "./mix";
import { Dropdown } from "./dropdown";
import type { PanelHost } from "./panels";
import { android } from "@polymer-fe/frontend/platform";
import type { ChromeStyle } from "@polymer-fe/frontend";
import { Color } from "@polymer-fe/theme-shell/color";
import { MenuStyle, type MenuEntry, type MenuPage, type MenuFrame, type ShellScreen } from "@polymer-fe/theme-shell/menu";
import type { Home } from "./home";
import { Glyph } from "./glyph";
import { FocusMotion } from "./motion";
import { Swipe } from "./swipe";
import { Pods } from "./pods";
import font from "./ui/nunito_extrabold.ttf?url";
import { accents, type Cocoon } from "./theme";
import "./menu.css";

const sections: Record<string, [string, string?]> = {
  "Emulator settings": ["gamepad"], "Shader": ["effect"], "Quit game": ["stop_circle"], "Suspend game": ["pause"],
  "Look & feel": ["appearance", "Make Silk yours"],
  "Grid & layout": ["grid_layout", "Configure display behavior"],
  "Library & data": ["library", "Platforms, folders and game data"],
  "Integrations": ["people", "Manage linked services"],
  "System & advance": ["settings", "Miscellaneous config"],
  "About Silk": ["info", "Version and credits"],
  "Grid settings": ["grid", "Adjust home screen grid behavior and layout"],
  "Icon settings": ["shapes", "Configure how icons look for apps and games"],
  "Dock settings": ["dock", "Configure the dock layout and behavior"],
  "Animation settings": ["four_point_star", "Change the animation settings of Silk"],
  "Hero artwork": ["hero", "Configure artwork and logos"],
  "Themes": ["theme", "Change how Silk looks"],
  "Icon overlays": ["cursor_place"], "Smart folder icons": ["folder"], "Smart folder logos": ["keyboard"],
  "Smart folder heroes": ["hero"], "Background music": ["music"], "Sound effects": ["volume"],
  "Main wallpaper": ["wallpaper"], "External wallpaper": ["wallpaper"], "Colors": ["palette"],
  "Accounts": ["people"], "Plugins": ["settings"],
  "Accent color": ["bucket"],
  "Surface material": ["surface_material", "Choose between solid and glass"],
  "Icon style": ["shapes", "Choose how accent icons are rendered"],
  "Apps": ["app_drawer"], "Manage folders": ["grid_layout"], "New": ["add"], "Sort": ["filter"],
  "Search": ["search"], "Edit grid": ["edit"], "Silk settings": ["settings"],
};

const symbols: [RegExp, string][] = [
  [/^Installed|^Sign in/i, "check"], [/^Available|^Resources/i, "grid"], [/^Updates|^Update all/i, "refresh"],
  [/^Install signed|^Import/i, "folder"], [/^ScreenScraper|^RetroAchievements/i, "people"], [/download/i, "download"], [/controller mapping/i, "gamepad_mapping"], [/restore|reset/i, "refresh"],
  [/volume/i, "volume"], [/save/i, "save"], [/controller|input/i, "gamepad"],
  [/hide|hidden/i, "hide"], [/move tile/i, "move"], [/remove|delete/i, "trash"],
  [/folder|library|storage/i, "folder"], [/favorite/i, "star_outline"], [/launch|resume/i, "play"],
  [/edit|rename|artwork/i, "edit"], [/grid|row/i, "rows"], [/keyboard/i, "keyboard"], [/clock/i, "clock"],
];

export class SilkMenu extends MenuStyle {
  private opened?: MenuPage;
  private frame?: MenuFrame;
  private pluginIcons = new Map<string, Promise<string | null>>();
  private marker?: { page: MenuPage; node: HTMLElement; motion: FocusMotion; target: number };

  constructor(private display: ShellScreen, private theme: Cocoon, private home: () => Home | null, private context: () => PanelHost) {
    super(display, theme.menu());
    this.hover = !android;
    this.previewRows = 1;
    this.text.font = this.title.font = this.footer.font = "Nunito";
    this.title.size = this.unit * 20;
    this.text.size = this.unit * 16;
    this.footer.size = this.unit * 13;
  }

  private get unit() { return Math.min(this.display.width / 640, this.display.height / 360); }

  override chrome(): ChromeStyle {
    const c = this.theme.palette;
    const selection = Color.hex(Color.lerp(this.selector, this.selectorEnd, 0.5));
    const selectionText = Color.hex(this.selected);
    const glass = String(this.theme.settings.surface_material).toUpperCase() === "GLASS";
    const button = {
      fill: c.tile_background, text: c.text_primary, stroke: c.tile_border,
      focusFill: selection, focusText: selectionText, glow: c.accent_glow, gloss: "#ffffff18",
    };
    return {
      scrim: "#080b1990", surface: c.card_gradient_start, footer: c.card_gradient_end,
      border: c.tile_border, borderWidth: 1, divider: c.divider, shadow: c.drop_shadow,
      rounding: 22, padding: 22, width: 526, align: "start",
      title: { font, size: 22, color: c.text_primary, uppercase: false },
      body: { font, size: 16, color: c.text_primary },
      accent: c.accent_gradient_start, selection, selectionText, focusRing: c.accent_gradient_end,
      button, primary: { ...button, fill: selection, text: selectionText, strong: true },
      buttons: "inset", buttonRounding: 12, buttonOrder: "cancel-first",
      choice: { rounding: 12, marker: false, glow: c.accent_glow, height: 4.5 },
      glass: glass ? { tint: c.card_gradient_start } : undefined,
    };
  }

  override panel(_width: number) {
    const node = document.createElement("div");
    node.className = "silk-menu";
    this.theme.apply(node);
    node.style.fontSize = this.unit + "px";
    return node;
  }

  private layout(page: MenuPage) {
    if (page.horizontal) return "pods";
    if (page.title === "Main menu" || page.title === "Game options") return "drawer";
    if (page.title === "Settings") return "settings";
    if ("tile" in page) return "context";
    return page.text ? "dialog" : "detail";
  }

  visibleRows(page: MenuPage) {
    const h = this.display.height / this.unit;
    switch (this.layout(page)) {
      case "pods": return 7;
      case "drawer": return Math.floor(h / 74);
      case "context": {
        const sliders = page.entries.filter(row => row.kind === "slider").length;
        return Math.max(1, Math.floor((h - 60 - Math.min(sliders, Math.floor((h - 60) / 86)) * 36) / 50));
      }
      case "settings": return Math.floor((h - 68) / 62);
      case "dialog": return Math.max(1, Math.floor((h - 180) / 58));
      default: {
        const icons = page.title === "Icon settings" || page.title === "Icons & focus";
        const available = h - 56 - (icons ? 84 : page.title === "Look & feel" ? 38 : 0);
        const sliders = page.entries.filter(entry => entry.kind === "slider").length;
        if (sliders * 86 > available) return Math.max(1, Math.floor(available / 86));
        return Math.max(1, Math.floor((available - 28 * sliders) / 58));
      }
    }
  }

  private label(style: string, text = "") {
    const span = document.createElement("span");
    span.className = style;
    span.textContent = text;
    return span;
  }

  override shortcut(page: MenuPage, action: InputAction) {
    if (!(page instanceof ThemeMix) || action.type !== "option") return false;
    page.commit();
    return true;
  }

  override openChoice(index: number) {
    const frame = this.frame;
    const entry = frame?.entries[index];
    const anchor = frame?.list.children[index - frame.first]?.querySelector(".dropdown");
    if (!frame || !anchor || entry?.kind !== "choice" || !entry.choices.length) return false;
    new Dropdown(this.context(), anchor.getBoundingClientRect(), entry, value => frame.choose(index, value));
    return true;
  }

  decorate(frame: MenuFrame) {
    this.frame = frame;
    const { panel, title, list, page, entries, cursor, first } = frame;
    const layout = this.layout(page);
    panel.classList.add(layout);
    const home = this.home();
    if ("emulator" in page) panel.classList.add("emulator");
    if (home) this.backdrop(home.node, ["context", "drawer", "pods"].includes(layout));
    title.style.cssText = list.style.cssText = "";
    title.className = "sheet-title";
    list.className = "sheet-list";
    const back = this.label("return");
    back.append(Glyph.hint("B"), Glyph.icon(layout === "settings" ? "home" : "back"));
    back.addEventListener("click", frame.back);
    title.replaceChildren(back, this.label("page-title", page.title));
    if (layout === "drawer" || layout === "context" || layout === "pods") {
      panel.addEventListener("click", event => { if (event.target === panel) frame.back(); });
    }
    if (layout === "drawer") panel.append(Glyph.icon("grub", this.theme));
    if (layout === "context") {
      const preview = home?.preview();
      if (preview) {
        title.insertBefore(preview.icon, title.firstChild);
        if (this.opened !== page && this.theme.settings.animation_speed !== "NONE") {
          this.lift(preview.icon, preview.origin, title, list);
        }
      }
    }
    if (page.title === "Icon settings" || page.title === "Icons & focus") {
      const samples = this.label("icon-samples");
      for (const name of ["Normal", "Selected"]) {
        const sample = this.label("sample");
        const face = this.label("sample-face");
        face.append(this.label("sample-art"));
        sample.append(face, this.label("secondary", name));
        samples.append(sample);
      }
      panel.insertBefore(samples, list);
    }
    if (page instanceof ThemeMix) page.decorate(panel, title);
    this.opened = page;
    const visible = this.visibleRows(page);
    if (layout === "context" && list.children.length > visible) list.lastElementChild?.remove();
    if (entries.length > visible) new Swipe(list, (_, dy) => {
      const distance = Math.max(1, Math.round(Math.abs(dy) / (this.unit * 60)));
      const next = Math.max(0, Math.min(entries.length - 1, cursor - Math.sign(dy) * distance));
      frame.step(next - cursor);
    });
    for (const [i, row] of Array.from(list.children).entries()) {
      const index = first + i;
      this.row(row as HTMLElement, entries[index], layout, index === cursor, value => frame.choose(index, value), delta => frame.adjust(index, delta));
    }
    const selected = list.children[cursor - first] as HTMLElement | undefined;
    if (selected) {
      if (panel.getAttribute("data-cursor")?.endsWith("ANIMATED")) this.animate(selected);
      this.moveMarker(frame, selected, layout);
    }
    if (layout === "pods") return;
    const more = first + visible < entries.length;
    if (first || more) {
      const scroll = this.label("scroll");
      scroll.toggleAttribute("data-up", !more);
      scroll.append(Glyph.icon(more ? "overflow_down" : "overflow_up", this.theme));
      scroll.addEventListener("click", () => {
        const target = more ? first + visible : first - 1;
        frame.step(target - cursor);
      });
      panel.append(scroll);
    }
  }

  private backdrop(node: HTMLElement, visible: boolean) {
    if (visible === node.hasAttribute("data-blur")) return;
    node.toggleAttribute("data-blur", visible);
    if (!visible) return;
    const animate = this.theme.settings.animation_speed !== "NONE";
    const start = performance.now();
    node.style.setProperty("--menu-blur", animate ? "1em" : "5em");
    const fade = (now: number) => {
      if (!node.hasAttribute("data-blur")) return;
      const t = animate ? Math.max(0, Math.min(1, (now - start) / 200)) : 1;
      node.style.setProperty("--menu-blur", (1 + t * 5) + "em");
      if (t < 1) requestAnimationFrame(fade);
    };
    requestAnimationFrame(fade);
  }

  private lift(icon: HTMLElement, origin: DOMRect, title: HTMLElement, list: HTMLElement) {
    const label = title.lastElementChild as HTMLElement;
    list.style.opacity = label.style.opacity = icon.style.opacity = "0";
    requestAnimationFrame(start => {
      if (!icon.isConnected) return;
      const rect = icon.getBoundingClientRect();
      const dx = origin.left - rect.left + (origin.width - rect.width) / 2;
      const dy = origin.top - rect.top + (origin.height - rect.height) / 2;
      const scale = origin.width / (rect.width || 1);
      const frame = (now: number) => {
        if (!icon.isConnected) return;
        const t = Math.min(1, (now - start) / 410);
        const progress = Math.min(1, t * 1.55);
        const remaining = (1 - progress) ** 3 * (1 + 3 * progress);
        const arc = Math.sin(progress * Math.PI);
        const angle = 11 * arc * Math.cos(progress * Math.PI * 1.5);
        icon.style.opacity = "1";
        icon.style.transform = "translate(" + dx * remaining + "px," + (dy * remaining - arc * 33 * this.unit) +
          "px) rotate(" + angle + "deg) scale(" + (1 + (scale - 1) * remaining) + ")";
        label.style.opacity = String(Math.max(0, Math.min(1, 4 * t - 0.6)));
        const reveal = Math.min(1, Math.max(0, (t - 0.52) / 0.23));
        list.style.opacity = String(reveal);
        list.style.setProperty("--reveal", String(Math.min(1, Math.max(0, (t - 0.52) / 0.48))));
        if (t < 1) requestAnimationFrame(frame);
        else icon.style.removeProperty("transform");
      };
      frame(start);
    });
  }

  private moveMarker({ page, cursor, first, list }: MenuFrame, node: HTMLElement, layout: string) {
    if (layout === "pods") return;
    const heights: Record<string, number> = { drawer: 74, settings: 62, context: 50 };
    const offset = Array.from(list.children).slice(0, cursor - first).reduce((sum, row) => {
      if (row.classList.contains("slider-row")) return sum + 86;
      if (row.classList.contains("palette")) return sum + 96;
      if (row.classList.contains("search")) return sum + 56;
      return sum + (heights[layout] ?? 58);
    }, 0);
    const target = offset * this.unit;
    if (this.marker?.page !== page) {
      this.marker?.motion.clear();
      const motion = new FocusMotion(String(this.theme.settings.animation_speed ?? "FAST"), ([y]) => {
        const marker = this.marker!;
        marker.node.style.setProperty("--travel", y - marker.target + "px");
      });
      this.marker = { page, node, motion, target };
    }
    const marker = this.marker;
    marker.target = target;
    marker.node = node;
    marker.motion.select([target]);
    marker.motion.redraw();
  }

  private pluginIcon(id: string, glyph: HTMLElement) {
    let icon = this.pluginIcons.get(id);
    if (!icon) {
      const plugin = window.Polymer.plugin.get(id);
      if (!plugin) return;
      icon = plugin.icon().catch(() => null);
      this.pluginIcons.set(id, icon);
    }
    void icon.then(url => {
      if (!url || !glyph.isConnected) return;
      glyph.replaceChildren();
      glyph.style.background = 'url("' + url + '") center / contain no-repeat';
    });
  }

  private animate(row: HTMLElement) {
    const now = performance.now();
    FocusMotion.sweep(row, FocusMotion.phase(now));
    setTimeout(() => { if (row.isConnected) this.animate(row); }, Math.ceil(50 - now % 50));
  }

  private row(row: HTMLElement, entry: MenuEntry, layout: string, current: boolean, choose: (value: string) => void, adjust: (delta: number) => void) {
    const slider = entry.kind === "slider" ? row.lastElementChild : null;
    row.style.cssText = "";
    row.className = "sheet-row";
    row.toggleAttribute("data-current", current);
    row.setAttribute("aria-label", entry.label);
    if (layout === "pods") {
      const pod = Pods.tiles().find(tile => tile.title === entry.label);
      row.replaceChildren();
      if (pod) row.style.backgroundImage = 'url("' + pod.art + '")';
      else row.append(Glyph.icon("trash"));
      return;
    }
    const [icon, subtitle] = sections[entry.label] ?? [symbols.find(([pattern]) => pattern.test(entry.label))?.[1] ?? "settings"];
    const sticker = layout === "drawer" || layout === "context" || layout === "settings" && current;
    const text = this.label("sheet-copy");
    text.append(this.label("primary", entry.label));
    if (subtitle) text.append(this.label("secondary", subtitle));
    const glyph = Glyph.icon(icon, sticker ? this.theme : undefined);
    row.replaceChildren(glyph, text);
    if ("pluginId" in entry && typeof entry.pluginId === "string") this.pluginIcon(entry.pluginId, glyph);
    if ("checked" in entry) {
      row.setAttribute("role", "radio");
      row.setAttribute("aria-checked", String(entry.checked));
      row.append(this.label("radio"));
    }
    if (layout === "settings" && entry.label === "Search") row.classList.add("search");
    if (entry.kind === "submenu" && layout !== "settings") row.append(Glyph.icon("arrow_right"));
    if (entry.kind === "choice") this.choices(row, text, entry, choose);
    if (slider) {
      row.classList.add("slider-row");
      slider.className = "range";
      const controls = this.label("slider-controls");
      const less = this.label("increment", "−");
      const more = this.label("increment", "+");
      less.addEventListener("click", event => { event.stopPropagation(); adjust(-1); });
      more.addEventListener("click", event => { event.stopPropagation(); adjust(1); });
      controls.append(slider.lastElementChild!, less, slider, more);
      text.append(controls);
    }
  }

  private choices(row: HTMLElement, text: HTMLElement, entry: Extract<MenuEntry, { kind: "choice" }>, choose: (value: string) => void) {
    const colors = entry.label === "Accent color";
    const toggle = entry.choices.length === 2 && entry.choices.some(choice => choice.value === "true");
    if (toggle) {
      const track = this.label("toggle");
      track.toggleAttribute("data-on", entry.value === "true");
      track.append(this.label("thumb"));
      row.append(track);
      return;
    }
    const options = this.label(colors ? "swatches" : "segments");
    if (colors) {
      row.classList.add("palette");
      text.append(options);
    } else row.append(options);
    const compact = !colors && ("dropdown" in entry || entry.choices.length > 3 || entry.choices.some(choice => choice.label.length > 11));
    if (compact) options.className = "dropdown";
    for (const option of entry.choices) {
      const active = option.value === entry.value;
      if (compact && !active) continue;
      const item = this.label("option", colors ? "" : option.label);
      if (colors && active) item.append(Glyph.icon("check"));
      item.toggleAttribute("data-active", active);
      if (colors) item.style.backgroundImage = "linear-gradient(180deg," + accents[option.value].join(",") + ")";
      if (!compact) item.addEventListener("click", event => { event.stopPropagation(); choose(option.value); });
      options.append(item);
    }
    if (compact) options.append(Glyph.icon("arrow_down"));
  }
}
