export type GridSettings = { rows: number; presentation: string; splitPercent: number };

export class Layout {
  readonly rows: number;
  readonly columns: number;
  readonly cell: number;
  readonly split: boolean;
  readonly tile: number;
  readonly top: number;
  readonly hero: number;
  readonly unit: number;
  readonly gutter: number;

  constructor({ rows, presentation, splitPercent }: GridSettings, width: number, height: number) {
    this.rows = rows;
    this.split = presentation === "split" || (presentation === "auto" && rows < 3);
    this.unit = Math.max(1, Math.min(width, height)) / 480;
    const content = height - 52 * this.unit;
    const ratio = splitPercent ? splitPercent / 100 : rows === 1 ? 0.6 : 0.5;
    this.hero = this.split ? content * (ratio - 0.1) : 0;
    this.top = this.split ? this.hero + 8 * this.unit : 76 * this.unit;
    const available = Math.max(1, content - this.top - (12 + 8) * this.unit);
    this.cell = rows === 1 ? Math.max(1, Math.min(available, height * 0.35)) : available / rows;
    if (rows === 1) this.top += available - this.cell;
    this.tile = this.cell * 0.8;
    this.gutter = 30 * this.unit;
    this.columns = Math.max(1, Math.floor((width - 2 * this.gutter) / this.cell));
  }

  range(index: number, first: number, total: number) {
    const column = Math.floor(index / this.rows);
    const last = Math.max(0, Math.ceil(total / this.rows) - this.columns);
    const start = Math.min(last, column, Math.max(first, column - this.columns + 1));
    return { offset: start * this.rows, limit: (this.columns + 1) * this.rows };
  }

  move(index: number, total: number, direction: string) {
    const { rows, columns } = this;
    const row = index % rows;
    if (direction === "up") return row > 0 ? index - 1 : index;
    if (direction === "down") return row + 1 < rows && index + 1 < total ? index + 1 : index;
    const steps: Record<string, number> = { left: -1, right: 1, previous: -columns, next: columns };
    const last = Math.floor((total - 1) / rows);
    const column = Math.floor(index / rows) + (steps[direction] ?? 0);
    return Math.min(total - 1, Math.max(0, Math.min(last, column)) * rows + row);
  }

  apply(node: HTMLElement) {
    node.setAttribute("data-layout", this.split ? "split" : "wallpaper");
    const style = node.style;
    style.fontSize = this.unit + "px";
    style.setProperty("--hero", this.hero + "px");
    style.setProperty("--top", this.top + "px");
    style.setProperty("--gutter", this.gutter + "px");
    style.setProperty("--cell", this.cell + "px");
    style.setProperty("--inset", (this.cell - this.tile) / 2 + "px");
    style.setProperty("--label", Math.min(13 * this.unit, this.tile * 0.14) + "px");
    style.setProperty("--rows", String(this.rows));
  }
}
