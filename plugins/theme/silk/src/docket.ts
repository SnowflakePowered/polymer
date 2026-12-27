export class Docket {
  readonly tile: number;
  readonly list: number;
  readonly gap: number;
  readonly listGap: number;
  readonly scale: number;
  readonly column: number;
  readonly top: number;
  readonly listTop: number;
  readonly card: { left: number; top: number; width: number; height: number };
  readonly visible: number;
  readonly columns: number;

  constructor(width: number, height: number, unit: number) {
    const side = 16 * unit;
    const wide = width >= height * 1.75;
    const top = Math.max(24 * unit, Math.min(height * 0.07, 48 * unit));
    const tile = this.tile = wide
      ? Math.min(height * 0.205, (width - side * 2) / 7.5)
      : Math.min((height - top) * 0.27, (width - side * 2) / 5.2);
    const gap = this.gap = tile * (wide ? 0.235 : 0.14);
    this.scale = wide ? 1.22 : 1;
    this.column = wide ? side + tile + gap : side;
    this.list = tile * (wide ? 0.91 : 0.78);
    this.listGap = gap * (wide ? 1 : 0.6);
    const lift = (this.scale - 1) * tile / 2;
    this.top = Math.max(top, lift + tile * this.scale * 0.12 + unit * 6);
    this.listTop = this.top + tile + lift + gap;
    const left = wide ? this.column + (tile + this.list) / 2 + gap * 0.7 : side + tile + gap * 1.5;
    const y = this.listTop - (wide ? 0.33 * gap : 0);
    this.card = { left, top: y, width: wide ? Math.max(tile * 2, width - 2 * left) : width - left - side,
      height: height - y - gap * (wide ? 0.7 : 1) };
    this.visible = Math.max(1, Math.floor((height - this.listTop + this.listGap) / (this.list + this.listGap)));
    this.columns = Math.ceil(width / (tile + gap));
  }

  place(button: HTMLElement, distance: number, list: boolean) {
    const size = list ? this.list : this.tile;
    const x = list ? this.column + (this.tile - size) / 2 : this.column + distance * (size + this.gap);
    const y = list ? this.listTop + distance * (size + this.listGap) : this.top;
    button.style.visibility = list && (distance <= -1 || distance >= this.visible) ? "hidden" : "visible";
    button.style.setProperty("--cell", size + "px");
    button.style.setProperty("--inset", "0px");
    button.style.setProperty("--label", size * 0.12 + "px");
    const scale = list ? 1 : 1 + (this.scale - 1) * Math.max(0, 1 - Math.abs(distance));
    button.style.transform = "translateX(" + x + "px) translateY(" + y + "px) scale(" + scale + ")";
    return [x + size / 2, y + size / 2, size * scale / 2, 0];
  }
}
