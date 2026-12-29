import type { Layout } from "./layout";
import type { Cocoon } from "./theme";
import type { Tile } from "./library";
import { FocusMotion, stiffness, Transition } from "./motion";

export class HomeMotion {
  private grid = new Transition();
  private landing = 0;
  private label = new Transition();
  private artwork = new Transition();
  private hover = new Map<HTMLElement, number>();
  private ratio: number;
  private points = new Map<string, number[]>();
  private lastLayout?: Layout;
  private lastOffset = 0;
  private lastTitle?: string;
  private measure?: HTMLElement;
  private force: number;
  private duration: number;

  constructor(theme: Cocoon) {
    const speed = String(theme.settings.animation_speed ?? "FAST");
    this.ratio = theme.number("hover_scale", 1, 0.5) / theme.number("icon_scale", 0.87, 0.5);
    this.force = stiffness[speed] ?? stiffness.FAST;
    this.duration = speed === "SNAPPY" ? 55 : speed === "NORMAL" ? 200 : 100;
  }

  settle(draw?: () => void, immediate = false) {
    clearTimeout(this.landing);
    if (!draw) return;
    if (immediate || !this.force) draw();
    else this.landing = setTimeout(draw, Math.max(130, 5000 / Math.sqrt(this.force)));
  }

  place(layout: Layout, tiles: Tile[], buttons: HTMLElement[], targets: number[][], offset: number,
    paint: (positions: number[][], moving: boolean) => void) {
    const old = this.points;
    const previous = this.lastLayout;
    const resize = !!previous && (previous.rows !== layout.rows || previous.cell !== layout.cell);
    const scroll = previous === layout && !layout.pages && !layout.flow && !layout.docket ? (offset - this.lastOffset) / layout.rows * layout.cell : 0;
    this.lastOffset = offset;
    this.lastLayout = layout;
    const start = tiles.map((tile, i) => {
      const point = old.get(tile.id);
      if (point?.[2]) return point;
      const [x, y, r] = targets[i];
      return [x + scroll, y, old.size && !scroll ? r * 0.8 : r];
    });
    const transforms = buttons.map(button => layout.flow || layout.docket ? button.style.transform : "");
    const current = targets.map(point => point.slice());
    this.points = new Map(tiles.map((tile, i) => [tile.id, current[i]]));
    const changed = targets.some(([x, y, r], i) => x !== start[i][0] || y !== start[i][1] || r !== start[i][2]);
    const flow = layout.flow && !resize;
    const force = changed && old.size && this.force ? flow ? 400 : this.force : 0;
    const swap = !scroll && !resize && !layout.docket && buttons[0]?.closest("[data-moving]");
    this.grid.run(force, resize ? 0.85 : flow ? 0.8 : swap ? 0.7 : 1, (t, elapsed) => {
      const moving = elapsed !== Infinity;
      buttons.forEach((button, i) => {
        const point = current[i], goal = targets[i];
        for (let j = 0; j < 3; j++) point[j] = start[i][j] + (goal[j] - start[i][j]) * t;
        const dx = point[0] - goal[0], dy = point[1] - goal[1];
        const scale = goal[2] ? point[2] / goal[2] : 1;
        if (!goal[2]) button.style.visibility = moving && old.get(tiles[i].id)?.[2] ? "visible" : "hidden";
        button.style.transform = moving ? "translateX(" + dx + "px) translateY(" + dy + "px) " + transforms[i] + " scale(" + scale + ")" : transforms[i];
        const enter = !old.has(tiles[i].id);
        if (enter || button.style.opacity) button.style.opacity = moving && enter ? String(FocusMotion.smoothstep(elapsed / this.duration)) : "";
      });
      paint(current, moving);
    });
  }

  follow(tiles: Tile[], positions: number[][], first: number) {
    this.grid.stop();
    this.lastOffset = first;
    this.points = new Map(tiles.map((tile, i) => [tile.id, positions[i]]));
  }

  select(previous?: HTMLElement, next?: HTMLElement) {
    if (!this.force || previous === next || this.ratio === 1) return;
    const leaving = previous?.querySelector<HTMLElement>(".face:not([data-standalone]) .art");
    const entering = next?.querySelector<HTMLElement>(".face:not([data-standalone]) .art");
    if (leaving && !this.hover.has(leaving)) this.hover.set(leaving, this.ratio);
    if (entering && !this.hover.has(entering)) this.hover.set(entering, 1);
    for (const [art, size] of this.hover) {
      if (!art.isConnected || art !== entering && Math.abs(size - 1) < 0.005) {
        art.style.transform = "";
        this.hover.delete(art);
      }
    }
    if (!this.hover.size) return;
    const start = new Map(this.hover);
    this.artwork.run(this.force, 1, (t, elapsed) => {
      for (const [art, from] of start) {
        const target = art === entering ? this.ratio : 1;
        const size = from + (target - from) * t;
        art.style.transform = elapsed === Infinity ? "" : "scale(" + size / target + ")";
        this.hover.set(art, size);
      }
      if (elapsed === Infinity) this.hover.clear();
    });
  }

  caption(node: HTMLElement, key: string) {
    const pill = node.classList.contains("surface");
    if (pill && key === this.lastTitle) return;
    const change = this.lastTitle !== undefined;
    this.lastTitle = pill ? key : undefined;
    this.label.stop();
    this.measure?.remove();
    this.measure = undefined;
    const style = node.style;
    if (!pill || !this.force) {
      style.width = style.transform = style.opacity = "";
      style.removeProperty("--caption-alpha");
      return;
    }
    const from = change ? node.getBoundingClientRect().width : 0;
    let width = 0;
    if (from) {
      const probe = this.measure = node.cloneNode(true) as HTMLElement;
      probe.style.width = "";
      probe.style.visibility = "hidden";
      node.parentElement!.append(probe);
    }
    this.label.run(this.force, 0.85, (t, elapsed) => {
      if (this.measure && elapsed > 0) {
        width = this.measure.getBoundingClientRect().width;
        if (width || elapsed === Infinity) {
          this.measure.remove();
          this.measure = undefined;
        }
      }
      const alpha = FocusMotion.smoothstep(elapsed / this.duration);
      style.width = from && elapsed !== Infinity ? from + ((width || from) - from) * t + "px" : "";
      style.setProperty("--caption-alpha", String(alpha));
      style.opacity = change ? "" : String(alpha);
      style.transform = "translate(-50%, -50%) translateY(" + (change ? -3 * Math.sin(Math.PI * Math.min(1, t)) : 12 * (1 - t)) + "em)";
    });
  }

  dispose() {
    clearTimeout(this.landing);
    this.grid.stop();
    this.label.stop();
    this.artwork.stop();
  }
}
