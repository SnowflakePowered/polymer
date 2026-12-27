import type { Layout } from "./layout";
import type { ScrollAxis } from "./gestures";

export class GridScroll implements ScrollAxis {
  readonly vertical: boolean;
  readonly limit: number;
  readonly page: number;
  readonly snap: number;
  readonly step: number;
  readonly visible: number;
  position: number;
  private positions: number[][] = [];
  private offset = -1;
  private row: number;
  private column: number;

  constructor(private layout: Layout, private total: number, cursor: number, first: number, expanded: boolean,
    public draw: (done: boolean) => void) {
    const { docket, flow, rows, columns, pages, width, stride } = layout;
    this.vertical = !!docket && expanded;
    this.visible = docket ? expanded ? docket.visible : docket.columns : columns;
    this.step = docket ? expanded ? docket.list + docket.listGap : docket.tile + docket.gap : stride;
    this.page = pages ? width : 0;
    this.snap = flow || docket ? this.step : 0;
    this.row = cursor % rows;
    this.column = Math.floor(cursor / rows) % columns;
    const count = Math.ceil(total / rows);
    const centered = flow || docket && !expanded;
    this.limit = pages ? (Math.ceil(count / columns) - 1) * width : Math.max(0, count - (centered ? 1 : this.visible)) * this.step;
    this.position = pages ? first / (rows * columns) * width : (centered ? cursor : first / rows) * this.step;
  }

  get first() {
    const { columns, rows } = this.layout;
    if (this.page) return Math.round(this.position / this.page) * columns * rows;
    return Math.floor(this.position / this.step) * rows;
  }

  get index() {
    const { width, gutter, rows } = this.layout;
    if (this.page) return Math.min(this.total - 1, this.first + this.column * rows + this.row);
    const position = this.position / this.step;
    const column = this.vertical ? Math.floor(position + this.visible / 2)
      : this.snap ? Math.round(position) : Math.floor(position + (width / 2 - gutter) / this.step);
    const last = Math.floor((this.total - 1 - this.row) / rows);
    return Math.max(0, Math.min(last, column)) * rows + this.row;
  }

  place(grid: HTMLElement, buttons: HTMLElement[], offset: number) {
    const { docket, flow, rows, cell } = this.layout;
    if (docket || flow) {
      const anchor = this.position / this.step - offset;
      return buttons.map((button, i) => this.layout.place(button, i - anchor, this.vertical));
    }
    const x = offset / rows * cell - this.position;
    if (this.offset !== offset || this.positions.length !== buttons.length) {
      this.offset = offset;
      this.positions = this.cells(buttons);
    }
    const index = this.index - offset;
    grid.style.transform = "translateX(" + x + "px)";
    this.positions.forEach((point, i) => {
      point[0] = this.layout.gutter + x + (Math.floor(i / rows) + 0.5) * cell + point[4];
      point[3] = Math.abs(i - index);
    });
    return this.positions;
  }

  private cells(buttons: HTMLElement[]) {
    const { rows, columns, cell, tile, top } = this.layout;
    const gap = this.page - columns * cell;
    return buttons.map((button, i) => {
      const shift = this.page ? Math.floor((this.offset + i) / (columns * rows)) * gap : 0;
      if (this.page) button.style.transform = "translateX(" + shift + "px)";
      return [0, top + (i % rows + 0.5) * cell, tile / 2, 0, shift];
    });
  }

  range() {
    const { rows, columns } = this.layout;
    if (this.page) {
      const size = columns * rows;
      return { offset: Math.max(0, this.first - size), limit: size * 3 };
    }
    const block = Math.max(2, Math.ceil(this.visible / 2));
    const anchor = Math.floor(this.position / this.step / block) * block;
    const buffer = this.layout.flow ? block * 2 : block;
    const offset = Math.max(0, anchor - buffer) * rows;
    return { offset, limit: (this.visible + buffer + 2 * block) * rows };
  }
}
