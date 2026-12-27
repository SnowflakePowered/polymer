import { Meter } from "./activity";
import type { InputAction } from "@polymer-fe/frontend/navigation";
import { Catalog, Downloads, features, type Listing } from "./catalog";
import { Glyph } from "./glyph";
import type { PanelHost } from "./panels";
import { Storefront, sections } from "./storefront";
import { Swipe } from "./swipe";
import "./store.css";

type Actions = {
  current?: string;
  packs: Record<string, string>;
  downloads: Downloads;
  apply(item: Listing): Promise<void>;
  updated(): Promise<void>;
  local(): void;
  search(value: string, change: (query: string) => void): void;
};

export class Store extends Storefront {
  private packages = window.Polymer.plugin.packages;
  private data = new Catalog();
  private page: "featured" | "categories" | "list" = "featured";
  private index = 0;
  private section = 0;
  private cursor = 0;
  private details: string[] = [];
  private photo = 0;
  private info = 0;
  private popup?: "filters" | "manage" | "remove";
  private choice = 0;
  private status = "";
  private busy = false;
  private timer = 0;
  private installed = () => void this.load(false);
  private changed = () => {
    if (!this.busy && !this.actions.downloads.pending.size && !this.data.refreshing) this.installed();
  };
  private redraw = () => this.render();
  private updateMeters = () => {
    for (const node of this.node.querySelectorAll<HTMLElement>("[data-package]")) {
      const status = this.actions.downloads.pending.get(node.getAttribute("data-package")!);
      if (status) Meter.draw(node, status);
    }
  };

  constructor(context: PanelHost, private actions: Actions) {
    super(context, "store");
    this.node.toggleAttribute("data-dark", parseInt(context.theme.palette.card_gradient_start.slice(1, 3), 16) < 128);
    this.packages.addEventListener("change", this.changed);
    actions.downloads.addEventListener("change", this.redraw);
    actions.downloads.addEventListener("progress", this.updateMeters);
    actions.downloads.addEventListener("installed", this.installed);
    this.node.addEventListener("wheel", event => this.move(0, Math.sign((event as WheelEvent).deltaY)));
    new Swipe(this.node, (dx, dy) => {
      if (Math.abs(dx) > Math.abs(dy)) this.move(-Math.sign(dx), 0);
      else this.move(0, -Math.sign(dy));
    });
    void this.start();
  }

  private async start() {
    this.render();
    const favorites = await localStorage.getItem("silk.favorites");
    if (favorites) this.data.favorites = new Set(JSON.parse(favorites));
    await this.load(false);
    if (this.node.isConnected) await this.load(true);
  }

  private async load(refresh: boolean) {
    await this.data.load(refresh);
    if (this.node.isConnected) this.render();
  }

  override close() {
    clearTimeout(this.timer);
    this.packages.removeEventListener("change", this.changed);
    this.actions.downloads.removeEventListener("change", this.redraw);
    this.actions.downloads.removeEventListener("progress", this.updateMeters);
    this.actions.downloads.removeEventListener("installed", this.installed);
    super.close();
  }

  private get detail() { return this.data.find(this.details.at(-1) ?? ""); }

  private list(section: number) {
    if (section === 5) return this.actions.local();
    if (section < 0) {
      this.section = section === -1 ? 0 : 3;
      return this.render();
    }
    this.section = this.data.category = section;
    this.page = "list";
    this.data.assets = section === 2;
    this.data.query = "";
    this.data.liked = false;
    this.data.filters.clear();
    this.cursor = 0;
    this.render();
    if (section === 4) void this.load(true);
  }

  private search() {
    this.screen.play("silk_open_search");
    if (this.page !== "list") this.list(0);
    this.actions.search(this.data.query, query => {
      this.data.query = query.trim();
      this.cursor = 0;
      this.render();
    });
  }

  private move(dx: number, dy: number) {
    const item = this.detail;
    if (this.popup) this.choice += dy || dx;
    else if (item) {
      this.photo = Math.max(0, Math.min(item.images.length - 1, this.photo + dx));
      if (dy) return this.scrollDetail(dy);
    } else if (this.page === "featured") {
      this.index = Math.max(0, Math.min(this.data.featured.length - 1, this.index + dx));
      if (dy > 0) { this.page = "categories"; this.section = 0; }
    } else if (this.page === "categories") {
      if (!this.section && dy < 0) this.page = "featured";
      this.section = Math.max(0, Math.min(sections.length - 1, this.section + dy));
    } else if (dx) return this.switchType();
    else this.cursor += dy;
    this.screen.play(dx ? "silk_carousel_move" : "navigate");
    this.render();
  }

  private switchType() {
    this.data.assets = !this.data.assets;
    this.data.filters.clear();
    this.cursor = 0;
    this.render();
  }

  private open(item?: Listing) {
    if (!item) return;
    this.details.push(item.id);
    this.info = this.photo = 0;
    this.screen.play("select");
    this.render();
  }

  private leave() {
    if (this.popup) this.popup = undefined;
    else if (this.details.length) {
      this.details.pop();
      this.info = this.details.length ? this.screen.height * 0.62 : 0;
      this.photo = 0;
    } else if (this.page === "list") this.page = "categories";
    else if (this.page === "categories") this.page = "featured";
    else return this.close();
    this.render();
  }

  protected handle(action: InputAction) {
    const { type, direction } = action;
    if (type === "back" || type === "pause") this.leave();
    else if (type === "move") this.move(direction === "right" ? 1 : direction === "left" ? -1 : 0,
      direction === "down" ? 1 : direction === "up" ? -1 : 0);
    else if (type === "activate") this.activate();
    else if (!this.popup) this.shortcut(type);
    return true;
  }

  private shortcut(type: InputAction["type"]) {
    const item = this.detail;
    if (type === "previous" || type === "next") this.move(type === "next" ? 1 : -1, 0);
    else if (item && type === "option") this.favorite(item);
    else if (item && type === "details" && item.installed) this.menu("manage");
    else if (!item && (type === "details" || type === "confirm")) this.search();
    else if (type === "option" && this.page === "list") this.menu("filters");
    else if (type === "option") this.actions.local();
  }

  private activate() {
    const item = this.detail;
    if (this.popup) this.choices()[this.choice]?.run();
    else if (item) this.download(item);
    else if (this.page === "list") this.open(this.data.results[this.cursor]);
    else if (this.page === "categories") this.list(this.section);
    else this.open(this.data.featured[this.index]);
  }

  private download(item: Listing) {
    if (this.actions.downloads.pending.has(item.id)) return;
    if (!item.installed || item.updateAvailable) this.actions.downloads.install(item);
    else void this.change(() => this.actions.apply(item));
  }

  private favorite(item: Listing) {
    const likes = this.data.favorites;
    if (!likes.delete(item.id)) likes.add(item.id);
    void localStorage.setItem("silk.favorites", JSON.stringify([...likes]));
    this.render();
  }

  private async change(operation: () => Promise<void>) {
    if (this.busy) return;
    this.busy = true;
    this.popup = undefined;
    this.status = "";
    try {
      await operation();
      if (this.node.isConnected) {
        await this.actions.updated();
        await this.load(false);
      }
    } catch (error) {
      this.status = String(error).split("\n")[0].replace(/^(Error: )+/, "");
    } finally {
      this.busy = false;
      if (this.node.isConnected) this.render();
    }
  }

  private menu(type: Store["popup"]) {
    this.popup = type;
    this.choice = 0;
    this.render();
  }

  private choices() {
    const item = this.detail;
    const rows: { label: string; checked?: boolean; run(): void }[] = [];
    if (this.popup === "filters") {
      const { filters, assets } = this.data;
      for (const [key, label] of features) {
        if (assets && ["wallpapers", "colour_scheme"].includes(key)) continue;
        rows.push({ label, checked: filters.has(key), run: () => {
          const add = !filters.delete(key);
          if (assets) filters.clear();
          if (add) filters.add(key);
          this.cursor = 0;
          this.render();
        } });
      }
      rows.push({ label: "Refresh", run: () => { this.menu(undefined); void this.load(true); } });
    } else if (item && this.popup === "remove") {
      rows.push({ label: "Cancel", run: () => this.leave() }, { label: "Remove", run: () =>
        this.change(async () => { await this.packages.remove(item.id); this.details.pop(); }) });
    } else if (item) {
      const active = Object.values(this.actions.packs).includes(item.id);
      rows.push({ label: active ? "Use theme defaults" : "Apply", run: () => this.change(() => this.actions.apply(item)) });
      if (item.managed) rows.push({ label: "Auto-update", checked: item.autoUpdate,
        run: () => this.change(() => this.packages.setAutoUpdate(item.id, !item.autoUpdate)) });
      if (item.id !== this.actions.current && !active) {
        rows.push({ label: "Remove", run: () => this.menu("remove") });
      }
    }
    return rows;
  }

  private render() {
    clearTimeout(this.timer);
    const item = this.detail;
    const waves = this.element("shop-waves");
    this.node.replaceChildren(waves);
    this.node.setAttribute("data-page", item ? "detail" : this.page);
    if (item) this.showDetail(item);
    else if (this.page === "list") this.browse();
    else if (this.page === "categories") this.categories(this.section, i => this.list(i));
    else this.landing();
    if (this.popup) this.showMenu();
    const status = this.status || this.data.error;
    if (status) this.node.append(this.element("shop-status", status, () => {
      this.status = this.data.error = "";
      void this.load(true);
      this.render();
    }));
  }

  private landing() {
    const items = this.data.featured;
    this.index = Math.max(0, Math.min(items.length - 1, this.index));
    this.node.append(this.element("awning"));
    this.header("Silk", () => this.leave());
    if (items.length) {
      this.featured(items, this.index, dx => dx ? this.move(dx, 0) : this.open(items[this.index]), this.actions.local);
      if (items.length > 1 && this.context.theme.settings.animation_speed !== "NONE") {
        this.timer = setTimeout(() => {
          this.index = (this.index + 1) % items.length;
          this.render();
        }, 8000);
      }
    } else this.node.append(this.element("shop-empty", this.data.refreshing || !this.data.error ? "Loading themes…" : "Tap to retry", () => void this.load(true)));
    this.arrow(false, () => this.move(0, 1));
  }

  private showMenu() {
    const mask = this.element("shop-mask", "", () => this.leave());
    const list = this.element("shop-options");
    const choices = this.choices();
    this.choice = Math.max(0, Math.min(choices.length - 1, this.choice));
    choices.forEach(({ label, checked, run }, i) => {
      const row = this.element("shop-option", "", run);
      row.toggleAttribute("data-current", this.choice === i);
      row.append(this.element("primary", label));
      if (checked !== undefined) row.append(Glyph.icon(checked ? "check" : "add"));
      list.append(row);
    });
    this.node.append(mask, list);
  }

  private browse() {
    const data = this.data;
    const bar = this.header(data.query, () => this.leave());
    const type = this.element("shop-switch", "", () => this.switchType());
    type.append(Glyph.hint("L1"), this.element("primary", data.assets ? "Assets" : "Themes"), Glyph.hint("R1"));
    bar.append(type, this.button("", data.assets ? "shapes" : "filter", () => this.menu("filters"), !!data.filters.size));
    if (data.category === 2 || data.liked) bar.append(this.button("", "heart", () => {
      data.liked = !data.liked;
      this.cursor = 0;
      this.render();
    }, data.liked));
    bar.append(this.button("X", "search", () => this.search()));
    const rows = data.results;
    this.cursor = Math.max(0, Math.min(rows.length - 1, this.cursor));
    if (!rows.length) {
      this.node.append(this.element("shop-empty", data.refreshing ? "Refreshing…" : "No matching results"));
      return;
    }
    const list = this.element("shop-list");
    const visible = Math.max(1, Math.floor((this.screen.height / parseFloat(this.node.style.fontSize) - 56) / 119));
    const first = Math.max(0, this.cursor - visible + 1);
    rows.slice(first, first + visible + 1).forEach((row, i) => {
      list.append(this.result(row, first + i === this.cursor, this.actions.downloads.pending.get(row.id), () => {
        this.cursor = first + i;
        this.open(row);
      }));
    });
    this.node.append(list);
    if (first + visible < rows.length) this.arrow(false, () => this.move(0, 1));
    else if (first) this.arrow(true, () => this.move(0, -1));
  }

  private showDetail(item: Listing) {
    const bar = this.header(item.name, () => this.leave());
    const pending = this.actions.downloads.pending.get(item.id);
    if (item.installed && !pending) bar.append(this.button("X", "menu", () => this.menu("manage")));
    bar.append(this.button("Y", "thumbs_up", () => this.favorite(item), this.data.favorites.has(item.id)));
    if (pending) bar.append(super.progress(item, pending));
    else bar.append(this.button("A", item.updateAvailable ? "refresh" : item.installed ? "check" : "download", () => this.download(item), true));
    const content = this.element("shop-content");
    const poster = this.element("shop-poster");
    poster.append(this.preview(item, this.photo));
    const strip = this.element("shop-strip");
    strip.append(this.button("", "overflow_left", () => this.move(-1, 0)), this.preview(item, this.photo),
      this.button("", "overflow_right", () => this.move(1, 0)));
    const text = this.element("shop-description");
    text.append(this.element("secondary", [item.authors.join(", "), item.metadata?.added, item.latest?.split(" · ")[0]].filter(Boolean).join("  •  ")),
      this.badges(item), this.element("shop-body", item.description ?? ""));
    const linked = this.data.linked(item);
    if (linked.length) text.append(this.element("secondary", "Linked assets"));
    for (const pack of linked) {
      const row = this.element("shop-linked", "", () => this.open(pack));
      row.append(this.preview(pack), this.element("secondary", pack.name), Glyph.icon("arrow_right"));
      text.append(row);
    }
    content.append(poster, strip, text);
    const viewport = this.element("shop-window");
    viewport.append(content);
    this.node.append(viewport);
    content.style.transform = "translateY(-" + this.info + "px)";
    this.arrow(false, () => this.move(0, 1));
    requestAnimationFrame(() => {
      if (content.isConnected) requestAnimationFrame(() => {
        if (content.isConnected) this.scrollDetail(0);
      });
    });
  }

  private scrollDetail(delta: number) {
    const content = this.node.querySelector<HTMLElement>(".shop-content");
    if (!content) return;
    const viewport = content.parentElement!.getBoundingClientRect().height;
    if (!viewport) return;
    const extent = Math.max(0, content.getBoundingClientRect().height - viewport + 36 * parseFloat(this.node.style.fontSize));
    this.info = Math.max(0, Math.min(extent, this.info + delta * viewport * 0.72));
    content.style.transform = "translateY(-" + this.info + "px)";
    this.node.querySelector(".shop-more")?.remove();
    if (extent > 0) {
      const up = this.info >= extent;
      this.arrow(up, () => this.move(0, up ? -1 : 1));
    }
  }
}
