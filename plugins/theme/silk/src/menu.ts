import type { ChromeStyle } from "@polymer-fe/frontend";
import { Color } from "@polymer-fe/theme-shell/color";
import { MenuStyle, type MenuFrame, type ShellScreen } from "@polymer-fe/theme-shell/menu";
import { Icons } from "./icons";
import type { Cocoon } from "./theme";
import "./menu.css";

const symbols: [RegExp, string][] = [
  [/volume/i, "volume"],
  [/save state/i, "save"],
  [/load state/i, "load"],
  [/shader/i, "shader"],
  [/suspend/i, "pause"],
  [/quit/i, "power"],
  [/controller|input/i, "controller"],
  [/folder|library|collection|storage|saves/i, "folder"],
  [/search|find/i, "search"],
  [/sort|order|arrange/i, "sort"],
  [/favorite|rating/i, "favorites"],
  [/new |create|add /i, "newly_added"],
  [/game|resume|launch/i, "play"],
  [/edit|rename|artwork|appearance/i, "edit"],
  [/grid|home|layout|themes/i, "all"],
  [/hidden|hide/i, "hidden"],
];

export class SilkMenu extends MenuStyle {
  constructor(private display: ShellScreen, private theme: Cocoon, private playing: () => string | undefined) {
    super(display, theme.menu());
    this.text.font = this.title.font = this.footer.font = "Roboto";
    this.title.size = this.unit * 34;
    this.text.size = this.unit * 18;
    this.footer.size = this.unit * 13;
  }

  private get unit() { return Math.min(this.display.width, this.display.height) / 480; }

  override chrome(): ChromeStyle {
    const c = this.theme.palette;
    const font = "theme:///resources/fonts/Roboto.ttf";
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

  override panel(width: number) {
    const node = super.panel(width);
    node.className = "silk-menu";
    this.theme.apply(node);
    node.style.fontSize = this.unit + "px";
    return node;
  }

  private symbol(label: string) {
    return symbols.find(([pattern]) => pattern.test(label))?.[1] ?? "settings";
  }

  decorate({ panel, title, list, page, entries, cursor, first }: MenuFrame) {
    const playing = this.playing();
    panel.classList.add("sheet");
    panel.style.width = Math.min(this.display.width * 0.91, 526 * this.unit) + "px";
    title.className = "sheet-title";
    const name = document.createElement("span");
    name.textContent = page.title === "Main menu" ? "Settings" : page.title;
    const count = document.createElement("span");
    count.className = "sheet-count";
    count.textContent = entries.length ? (cursor + 1) + " / " + entries.length : "";
    title.replaceChildren(Icons.symbol(this.symbol(name.textContent)), name, count);
    list.className = "sheet-list";
    const root = page.title === "Main menu" || page.title === "Game options";
    for (const [i, row] of Array.from(list.children).entries()) {
      const entry = entries[first + i];
      row.className = "sheet-row";
      row.toggleAttribute("data-current", cursor === first + i);
      if (root && entry) row.insertBefore(Icons.symbol(this.symbol(entry.label)), row.firstChild);
    }
    const footer = document.createElement("div");
    footer.className = "sheet-footer";
    const context = document.createElement("span");
    context.textContent = playing ?? this.theme.name;
    const hints = document.createElement("span");
    hints.textContent = "B   Back         A   Select";
    footer.append(context, hints);
    panel.append(footer);
  }
}
