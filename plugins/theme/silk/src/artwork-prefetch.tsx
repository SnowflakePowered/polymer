import { createSignal, For } from "solid-js";
import type { Layout } from "./layout";
import type { Tile } from "./library";

export class ArtworkPrefetch {
  private urls = createSignal<string[]>([]);
  private ahead?: { start: number; end: number; tiles: Promise<Tile[]> };
  private forward = true;
  private vertical = 0;

  constructor(private load: (offset: number, limit: number) => Promise<Tile[]>, private hero: boolean) {}

  View = () => <div class="prefetch" style={{ display: "none" }} aria-hidden="true">
    <For each={this.urls[0]()}>{url => <img src={url} />}</For>
  </div>;

  clear() {
    this.ahead = undefined;
    this.forward = true;
    this.vertical = 0;
    this.urls[1]([]);
  }

  move(from: number, to: number, rows: number) {
    if (from === to) return;
    const sameColumn = Math.floor(from / rows) === Math.floor(to / rows);
    this.vertical = sameColumn ? Math.sign(to - from) : 0;
    if (!sameColumn) this.forward = to > from;
  }

  stage(layout: Layout, visible: Tile[], offset: number, total: number, cursor?: number) {
    const count = Math.min(8, layout.rows * 2);
    const edge = this.forward ? offset + visible.length : offset;
    const start = this.forward ? edge : Math.max(0, edge - count);
    const end = this.forward ? Math.min(total, edge + count) : edge;
    const cached = this.ahead;
    const same = cached?.start === start && cached.end === end;
    if (same && cursor === undefined) return;
    const tiles = same ? cached.tiles : this.load(start, end - start);
    const request = this.ahead = { start, end, tiles };
    void tiles.then(upcoming => {
      if (this.ahead !== request) return;
      const urls = upcoming.map(tile => tile.art);
      if (cursor !== undefined) {
        const index = this.next(layout, cursor, total);
        const next = visible[index - offset] ?? upcoming[index - start];
        if (next && index !== cursor) urls.push(...this.preview(layout, next));
      }
      this.urls[1]([...new Set(urls.filter((url): url is string => !!url && !url.startsWith("data:")))]);
    }).catch(error => {
      if (this.ahead === request) this.ahead = undefined;
      console.warn("silk: artwork prefetch", error);
    });
  }

  private next(layout: Layout, cursor: number, total: number) {
    const horizontal = this.forward ? "right" : "left";
    const direction = this.vertical ? this.vertical > 0 ? "down" : "up" : horizontal;
    return layout.move(cursor, total, direction, false);
  }

  private preview(layout: Layout, tile: Tile) {
    const { dual, hero, docket, labels, settings } = layout;
    const background = settings.presentation === "hero" || this.hero && (dual || hero || docket);
    const logo = this.hero && (dual || hero) && (!labels || dual || settings.presentation === "split");
    return [background ? tile.hero : undefined, logo ? tile.logo : undefined];
  }
}
