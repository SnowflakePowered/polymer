import { Docket } from "./docket";

export type GridSettings = {
  rows: number; columns: number; view: string; paging: string; labels: string;
  presentation: string; splitPercent: number;
};

export class Layout {
  readonly rows: number;
  readonly columns: number;
  readonly cell: number;
  readonly tile: number;
  readonly top: number;
  readonly hero: number;
  readonly shift: number;
  readonly unit: number;
  readonly gutter: number;
  readonly dual: boolean;
  readonly width: number;
  readonly height: number;
  readonly flow: boolean;
  readonly pages: boolean;
  readonly labels: boolean;
  readonly docket?: Docket;
  readonly stride: number;

  constructor(readonly settings: GridSettings, width: number, height: number, dockTop: boolean) {
    const { view, presentation, splitPercent } = settings;
    this.dual = presentation === "stacked" || presentation === "beside";
    this.width = width = Math.max(1, presentation === "beside" ? width / 2 : width);
    this.height = height = Math.max(1, presentation === "stacked" ? height / 2 : height);
    const rows = this.rows = view === "grid" ? settings.rows : 1;
    this.flow = view === "cover" || view === "carousel";
    this.pages = view === "grid" && settings.paging === "page";
    this.labels = rows === 1 && settings.labels === "show" && view !== "docket";
    this.unit = Math.max(0.5, Math.min(width / 640, height / 360));
    const content = height - 52 * this.unit;
    if (view === "docket") this.docket = new Docket(width, content, this.unit);
    this.shift = dockTop && (this.dual || this.docket) ? 52 * this.unit : 0;
    const split = !this.docket && (presentation === "split" || (presentation === "auto" && rows === 1));
    const ratio = splitPercent ? splitPercent / 100 : rows === 1 ? 0.6 : 0.5;
    this.hero = split ? content * (ratio - 0.1) : 0;
    const header = this.dual ? 8 * this.unit : this.hero ? this.hero + 8 * this.unit : 76 * this.unit;
    const available = Math.max(1, content - header - 20 * this.unit);
    const usable = width - 32 * this.unit;
    const fixed = view === "grid" && settings.columns > 0;
    const cap = rows === 1 ? height * (this.labels ? 0.35 : 0.4) : available;
    this.cell = Math.min(available / rows, cap, fixed ? usable / settings.columns : usable);
    this.top = header + (available - this.cell * rows) / (rows === 1 ? 1 : 2);
    this.tile = this.cell * (rows === 1 && !this.labels ? 0.9 : 0.8);
    this.stride = this.cell * (view === "cover" ? 0.44 : view === "carousel" ? 0.38 : 1);
    this.columns = fixed ? settings.columns : Math.max(1, Math.floor(usable / this.stride));
    this.gutter = fixed || this.pages ? (width - this.columns * this.cell) / 2 : 16 * this.unit;
  }

  range(index: number, offset: number, total: number, expanded: boolean) {
    if (this.docket && expanded) {
      const limit = this.docket.visible;
      return { offset: Math.max(0, Math.min(total - limit, index, Math.max(offset, index - limit + 1))), limit };
    }
    if (this.flow || this.docket) {
      const count = this.docket?.columns ?? this.columns;
      const limit = count * 3 + 4;
      const start = index - count - 2;
      const buffered = index >= offset + count && index + count + 1 < offset + limit;
      return { offset: Math.max(0, buffered ? offset : start), limit };
    }
    const size = this.columns * this.rows;
    if (this.pages) return { offset: Math.floor(index / size) * size, limit: size };
    const column = Math.floor(index / this.rows);
    const last = Math.max(0, Math.ceil(total / this.rows) - this.columns);
    const start = Math.min(last, column, Math.max(Math.floor(offset / this.rows), column - this.columns + 1));
    return { offset: start * this.rows, limit: size + (this.settings.columns ? 0 : this.rows) };
  }

  move(index: number, total: number, direction: string, expanded: boolean) {
    if (this.docket && expanded) {
      const steps: Record<string, number> = { up: -1, down: 1, previous: -this.docket.visible, next: this.docket.visible };
      return Math.max(0, Math.min(total - 1, index + (steps[direction] ?? 0)));
    }
    const { rows, columns } = this;
    const row = index % rows;
    if (direction === "up") return row > 0 ? index - 1 : index;
    if (direction === "down") return row + 1 < rows && index + 1 < total ? index + 1 : index;
    const steps: Record<string, number> = { left: -1, right: 1, previous: -columns, next: columns };
    const last = Math.floor((total - 1) / rows);
    const column = Math.floor(index / rows) + (steps[direction] ?? 0);
    return Math.min(total - 1, Math.max(0, Math.min(last, column)) * rows + row);
  }

  place(button: HTMLElement, distance: number, list: boolean) {
    if (this.docket) return this.docket.place(button, distance, list);
    const cover = this.settings.view === "cover";
    const scale = 1 - Math.min(1, Math.abs(distance)) * (cover ? 0.5 : 0.4);
    const base = cover ? (this.width - this.cell) / 2 : this.gutter;
    const x = base + distance * this.stride + (cover ? Math.max(-1, Math.min(1, distance)) * this.tile * 0.25 : 0);
    const y = cover ? 0 : (1 - scale) * this.tile / 2;
    button.style.visibility = !cover && distance <= -1 ? "hidden" : "visible";
    button.style.zIndex = String(1000 - Math.round(Math.abs(distance)));
    button.style.transform = "translateX(" + x + "px) translateY(" + y + "px) scale(" + scale + ")";
    return [x + this.cell / 2, this.top + y + this.cell / 2, !cover && distance <= -1 ? 0 : this.tile * scale / 2, Math.abs(distance)];
  }

  apply(node: HTMLElement) {
    node.setAttribute("data-view", this.settings.view);
    node.setAttribute("data-layout", this.dual ? this.settings.presentation : this.hero ? "split" : "wallpaper");
    node.toggleAttribute("data-dual", this.dual);
    node.toggleAttribute("data-flow", this.flow);
    node.toggleAttribute("data-narrow", this.width < this.height * 1.1);
    const style = node.style;
    style.fontSize = this.unit + "px";
    style.setProperty("--shift", this.shift + "px");
    style.setProperty("--hero", this.hero + "px");
    style.setProperty("--top", this.top + "px");
    style.setProperty("--gutter", this.gutter + "px");
    style.setProperty("--cell", this.cell + "px");
    style.setProperty("--inset", (this.cell - this.tile) / 2 + "px");
    style.setProperty("--label", Math.min(13 * this.unit, this.tile * 0.14) + "px");
    style.setProperty("--rows", String(this.rows));
    if (this.docket) {
      for (const [name, value] of Object.entries(this.docket.card)) style.setProperty("--card-" + name, value + "px");
    }
  }
}
