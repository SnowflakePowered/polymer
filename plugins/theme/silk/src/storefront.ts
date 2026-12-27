import { Meter, type Progress } from "./activity";
import { features, type Listing } from "./catalog";
import { Glyph } from "./glyph";
import { Panel } from "./panels";

export const sections = [
  ["Popular", "Most downloaded themes", "crown"],
  ["New", "Recently added themes", "effect"],
  ["Browse", "Browse all asset packs", "cursor_place"],
  ["Installed", "Manage your downloads", "check"],
  ["Check for updates", "See if installed themes have updates", "download"],
  ["My themes", "Apply or import a local theme", "folder"],
];

export abstract class Storefront extends Panel {
  private lastFeature?: string;

  protected header(title: string, back: () => void) {
    const bar = this.element("store-head");
    const button = this.element("return", "", back);
    button.append(Glyph.hint("B"), Glyph.icon("back"));
    bar.append(button, this.element("page-title", title));
    this.node.append(bar);
    return bar;
  }

  protected button(key: string, icon: string, action: () => void, active = false) {
    const button = this.element("shop-button", "", action);
    if (key) button.append(Glyph.hint(key));
    button.append(Glyph.icon(icon));
    button.toggleAttribute("data-active", active);
    return button;
  }

  protected arrow(up: boolean, action: () => void) {
    const next = this.element("shop-more", "", action);
    next.toggleAttribute("data-up", up);
    next.append(Glyph.icon(up ? "overflow_up" : "overflow_down", undefined, "orange"));
    this.node.append(next);
  }

  protected preview(item: Listing, index = 0) {
    const box = this.element("shop-preview");
    const url = item.images?.[index];
    box.append(Glyph.icon(item.metadata?.category ? "shapes" : "palette", undefined, "orange"));
    if (url) {
      const image = this.picture(url);
      image.addEventListener("error", () => image.remove());
      box.append(image);
    }
    return box;
  }

  protected featured(items: Listing[], current: number, choose: (delta: number) => void, local: () => void) {
    const width = Math.min(this.screen.width * 0.7, this.screen.height * 1.245);
    const height = width * 33 / 56;
    const stage = this.element("shop-stage");
    stage.style.width = width + "px";
    stage.style.height = height + "px";
    const cards = new Map<number, HTMLElement>();
    const previous = items.findIndex(item => item.id === this.lastFeature);
    this.lastFeature = items[current]?.id;
    for (const offset of [-1, 1, 0]) {
      const item = items[current + offset];
      if (!item) continue;
      const frame = this.element("shop-frame", "", () => choose(offset));
      cards.set(offset, frame);
      const badge = this.element("shop-badge");
      badge.append(Glyph.icon(item.metadata?.category ? "shapes" : "palette"));
      frame.append(this.preview(item), badge);
      stage.append(frame);
    }
    const item = items[current];
    if (item) {
      const tag = this.element("shop-tag", "", local);
      const text = this.element("shop-label");
      text.append(this.element("page-title", item.name), this.element("secondary", item.authors.join(", ")));
      tag.append(Glyph.hint("Y"), text, Glyph.icon("palette"));
      stage.append(tag);
    }
    this.node.append(stage);
    const direction = previous >= 0 && Math.abs(previous - current) === 1 ? current - previous : 0;
    const start = performance.now();
    const slide = (now: number) => {
      if (!stage.isConnected) return;
      const t = direction && this.context.theme.settings.animation_speed !== "NONE"
        ? Math.max(0, 1 - (now - start) / 320) : 0;
      for (const [offset, frame] of cards) {
        const x = offset + direction * t ** 3;
        const distance = Math.min(1, Math.abs(x));
        frame.style.opacity = String(1 - distance * 0.3);
        frame.style.transform = "translateX(" + x * 89 + "%) scale(" + (1 - distance * 0.35) + ")";
        frame.style.zIndex = distance < 0.5 ? "1" : "0";
      }
      if (t > 0) requestAnimationFrame(slide);
    };
    slide(start);
  }

  protected categories(cursor: number, choose: (index: number) => void) {
    const menu = this.element("shop-categories");
    const first = cursor < 3 ? 0 : 3;
    sections.slice(first, first + 3).forEach(([title, subtitle, icon], index) => {
      const row = this.element("shop-section", "", () => choose(index + first));
      row.toggleAttribute("data-current", index + first === cursor);
      row.append(Glyph.icon(icon, undefined, "orange"), this.element("primary", title), this.element("secondary", subtitle));
      menu.append(row);
    });
    this.node.append(menu, this.element("shop-divider", "", () => choose(first ? -1 : -2)));
  }

  protected badges(item: Listing) {
    const icons = this.element("shop-features");
    for (const [name, , icon] of [...features].reverse()) {
      if (item.metadata?.features?.includes(name)) icons.append(Glyph.icon(icon, undefined, "orange"));
    }
    return icons;
  }

  protected progress(item: Listing, status: Progress) {
    const node = this.element("shop-pending");
    node.setAttribute("data-package", item.id);
    Meter.draw(node, status);
    return node;
  }

  protected result(item: Listing, active: boolean, status: Progress | undefined, open: () => void) {
    const row = this.element("shop-result", "", open);
    row.toggleAttribute("data-current", active);
    const text = this.element("shop-label");
    const counts = this.element("shop-counts");
    for (const [key, value] of [["download", item.metadata?.downloads], ["thumbs_up", item.metadata?.likes]] as const) {
      counts.append(Glyph.icon(key), this.element("secondary", String(value ?? 0)));
    }
    if (item.installed && !status) counts.append(this.element("secondary", item.updateAvailable ? "Update" : "Installed"));
    text.append(this.element("primary", item.name), this.element("secondary", item.authors.join(", ")), counts, status ? this.progress(item, status) : this.badges(item));
    row.append(this.preview(item), text);
    return row;
  }
}
