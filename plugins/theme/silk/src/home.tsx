import { android } from "@polymer-fe/frontend/platform";
import { createSignal, flush, For, Show, type Accessor } from "solid-js";
import { render } from "@solidjs/web";
import { Accounts, Clock, Wallpaper } from "./status";
import { GameTile, DocketCard } from "./tiles";
import { ArtworkPrefetch } from "./artwork-prefetch";
import { HomeGestures } from "./gestures";
import { GridScroll } from "./grid-scroll";
import { Glyph, Hint } from "./glyph";
import type { InputAction } from "@polymer-fe/frontend/navigation";
import type { Tile } from "./library";
import { Dock, type Shortcut } from "./dock";
import { Effects } from "./effects";
import { HomeMotion } from "./home-motion";
import { Layout } from "./layout";
import type { Preferences } from "./preferences";
import type { Cocoon } from "./theme";
import "./silk.css";

type Actions = {
  navigate(): void;
  loadTiles(offset: number, limit: number): Promise<Tile[]>;
  page(): void;
  scroll(): void;
  activate(tile: Tile, index: number): void;
  back(): void;
  move(index: number): void;
  shortcut(name: Shortcut, slot?: number): void;
  edit(): void;
  info(): void;
  notifications(): void;
  accounts(): void;
  zoom(delta: number): void;
};

type Page = {
  heading: string; tiles: Tile[]; roots: Tile[]; start: number; parent: number; pages: string;
  layout: Layout; single: boolean; showTitles: boolean; clock24: boolean;
};

function SelectionStage(props: {
  theme: Cocoon; page: Page; hero: boolean; item?: Tile; dockName: string; count: string;
  video(active: boolean): void; back(): void; accounts(): void; notifications(): void; caption(node: HTMLDivElement): void;
}) {
  const preview = () => props.hero && (props.page.layout.dual || props.page.layout.hero > 0);
  const pill = () => props.page.single && props.page.layout.labels;
  const logo = () => preview() && !pill() && props.item?.logo;
  const scale = () => props.theme.number(props.item?.folder ? "hero_folder_logo_scale" : "hero_logo_scale", 0.6, 0.1);
  const title = () => props.item?.title ?? (props.page.heading ? "No games" : "Loading library…");
  return <div class="stage">
    <Show when={props.page.layout.dual}><Wallpaper theme={props.theme} external video={props.video} /></Show>
    <div class="hero" data-text={!props.item?.logo && !pill() ? "" : undefined}>
      <Show when={preview() && props.item?.hero}>{src => <><img class="backdrop" src={src()} /><div class="shade" /></>}</Show>
    </div>
    <div class="bar">
      <Accounts theme={props.theme} open={props.accounts} />
      <div class="heading surface" onClick={props.back}>
        <Hint name="B" /><Glyph name="back" /><div class="folder-name">{props.page.heading}</div>
      </div>
      <Clock theme={props.theme} clock24={props.page.clock24} count={props.count} open={props.notifications} />
    </div>
    <div ref={props.caption} class={pill() ? "caption surface" : "caption"}
      style={{ display: props.page.single && !props.page.layout.labels ? "none" : undefined }}>
      <div class="subtitle">{props.item?.subtitle ?? (props.page.heading ? "Empty collection" : "")}</div>
      <div class="title"><Show when={logo()} fallback={title()}>
        {src => <img class="logo" src={src()} style={{ width: scale() * 100 + "%" }} />}
      </Show></div>
      <div class="dock-name">{props.dockName}</div>
    </div>
  </div>;
}

export class Home {
  readonly node = document.createElement("div");
  private paper!: HTMLDivElement;
  private caption!: HTMLDivElement;
  private grid!: HTMLDivElement;
  private strip!: HTMLDivElement;
  private unmount: () => void;
  private gestures: HomeGestures;
  private scroll?: GridScroll;
  private pendingOffset = -1;
  private readonly artwork: ArtworkPrefetch;
  private landed = false;
  private updateWindow!: (tiles: Tile[], pages: string) => void;
  private updatePage!: (page: Page) => void;
  private land!: (item: Tile | undefined) => void;
  private showDock!: (name: string) => void;
  private moving!: (text: string) => void;
  readonly effects: Effects;
  private positions: number[][] = [];
  private expanded = false;
  private roots: Tile[] = [];
  private parentIndex = 0;
  private rootPositions: number[][] = [];
  private visibleRoots: Tile[] = [];
  private dock: Dock;
  private layout: Layout;
  private motion: HomeMotion;
  private tiles: Tile[] = [];
  cursor = 0;
  private offset = 0;
  first = 0;
  private total = 0;
  private buttons: HTMLElement[] = [];

  constructor(private theme: Cocoon, private actions: Actions, private settings: Preferences, count: Accessor<string>) {
    this.node.className = "silk";
    theme.apply(this.node);
    this.motion = new HomeMotion(theme);
    this.artwork = new ArtworkPrefetch(actions.loadTiles, this.node.getAttribute("data-hero") !== "NONE");
    this.gestures = new HomeGestures(this.node, actions.zoom, vertical => this.beginScroll(vertical));
    this.layout = new Layout(settings, window.innerWidth, window.innerHeight, theme.settings.dock_on_top === true);
    this.dock = new Dock(theme, settings.dock, actions.shortcut, (name, index) => {
      const selected = this.buttons[this.cursor - this.offset];
      if (!!name !== this.node.hasAttribute("data-docked")) this.motion.select(name ? selected : undefined, name ? undefined : selected);
      this.node.toggleAttribute("data-docked", !!name);
      flush(() => this.showDock(name ?? ""));
      this.motion.caption(this.caption, name ?? this.current?.id ?? "");
      if (name) {
        actions.navigate();
        const shape = this.dock.shape;
        const radius = ({ SQUARE: 0, ROUNDED_SQUARE: 0.18, SQUIRCLE: 0.32 } as Record<string, number>)[shape] ?? 0.5;
        const { width, height, unit } = this.layout;
        const x = width / 2 + (index - (this.dock.slots.length - 1) / 2) * 44 * unit;
        const y = theme.settings.dock_on_top === true ? 36 * unit : height - 36 * unit;
        this.effects.select([x, y, 16 * unit], unit, radius);
      } else this.focus();
    });
    this.unmount = render(() => <this.Screen count={count()} />, this.node);
    flush();
    this.effects = new Effects(theme, this.node, this.paper);
    if (theme.settings.dock_on_top === true) this.node.setAttribute("data-dock-top", "");
  }

  private Screen = (props: { count: string }) => {
    const { actions, theme, settings, dock, artwork } = this;
    const [page, setPage] = createSignal<Page>({ tiles: [], roots: [], heading: "", pages: "", start: 0,
      layout: this.layout, single: false, parent: 0, clock24: settings.clock24, showTitles: settings.showTitles });
    const [item, setItem] = createSignal<Tile>();
    const [dockName, setDock] = createSignal("");
    const [moving, setMoving] = createSignal("");
    this.updatePage = setPage;
    this.updateWindow = (tiles, pages) => setPage(previous => ({ ...previous, tiles, pages }));
    this.land = setItem;
    this.showDock = setDock;
    this.moving = setMoving;
    const hero = this.node.getAttribute("data-hero") !== "NONE";
    const video = (active: boolean) => this.node.toggleAttribute("data-video", android && active);
    return <>
      <div class="panel">
        <div class="paper" ref={node => this.paper = node}><Wallpaper theme={theme} video={video} /></div>
        <Show when={page().layout.docket}><DocketCard tile={item()} heading={page().heading} hero={hero} /></Show>
        <div class="strip" ref={node => this.strip = node}>
          <For each={page().roots}>{(tile, i) =>
            <GameTile tile={tile} showTitles={page().showTitles} parent={i() + page().start === page().parent}
              activate={() => { dock.focus(-1); actions.activate(tile, i() + page().start); }} />
          }</For>
        </div>
        <div class="grid" ref={node => this.grid = node}>
          <For each={page().tiles}>{(tile, i) => <GameTile tile={tile} showTitles={page().showTitles}
            activate={() => this.activate(i() + this.offset)}
            edit={() => { dock.focus(-1); this.select(i() + this.offset); actions.edit(); }} />}</For>
        </div>
        <div class="pages">{page().pages}</div>
        <dock.View theme={theme} />
        {theme.settings.corner_hints !== false && <>
          <div class="back" onClick={actions.info}><Hint name="X" /><Glyph name="info" theme={theme} /></div>
          <div class="menu" onClick={actions.edit}><Hint name="Y" /><Glyph name="menu" theme={theme} /></div>
        </>}
      </div>
      <SelectionStage theme={theme} page={page()} hero={hero} item={item()} dockName={dockName()} count={props.count}
        video={video} back={actions.back} accounts={actions.accounts} notifications={actions.notifications} caption={node => this.caption = node} />
      <div class="moving surface">{moving()}</div>
      <artwork.View />
    </>;
  };

  private activate(index: number) {
    this.dock.focus(-1);
    if (this.cursor !== index && !this.node.hasAttribute("data-moving")) this.actions.move(index);
    else this.actions.activate(this.tiles[index - this.offset], index);
  }

  get panned() { return !!this.scroll; }

  stopScrolling() {
    this.gestures.stop();
  }

  private beginScroll(vertical: boolean) {
    if (!this.total || this.node.hasAttribute("data-moving")) return;
    const track = new GridScroll(this.layout, this.total, this.cursor, this.first, this.expanded, done => this.slide(track, done));
    if (vertical !== track.vertical) return;
    this.dock.focus(-1);
    this.motion.settle();
    this.motion.follow(this.tiles, this.positions, this.first);
    if (this.scroll) track.position = this.scroll.position;
    this.scroll = track;
    this.pendingOffset = -1;
    this.grid.style.left = "";
    this.grid.style.willChange = "transform";
    this.buttons.forEach(button => {
      button.style.transform = "";
      button.style.opacity = "";
    });
    return track;
  }

  private slide(track: GridScroll, done: boolean) {
    if (this.scroll !== track) return;
    this.landed = done;
    const { offset, limit } = track.range();
    const need = offset !== this.offset || this.tiles.length < Math.min(limit, this.total - offset);
    if (!need) this.pendingOffset = -1;
    else if (offset !== this.pendingOffset) void this.loadWindow(track, offset, limit);
    this.paintScroll(track);
  }

  private async loadWindow(track: GridScroll, offset: number, limit: number) {
    this.pendingOffset = offset;
    try {
      const tiles = await this.actions.loadTiles(offset, limit);
      if (this.scroll !== track || offset !== this.pendingOffset) return;
      this.pendingOffset = -1;
      this.tiles = this.reuse(tiles, offset);
      this.offset = offset;
      flush(() => this.updateWindow(this.tiles, this.pageLabel(track.first)));
      this.buttons = Array.from(this.grid.children) as HTMLElement[];
      this.paintScroll(track);
    } catch (error) {
      if (this.scroll === track && this.pendingOffset === offset) this.pendingOffset = -1;
      console.warn("silk: slide artwork", error);
    }
  }

  private paintScroll(track: GridScroll) {
    const index = track.index;
    this.positions = track.place(this.grid, this.buttons, this.offset);
    if (track.page && this.first !== track.first) {
      this.actions.page();
      this.updateWindow(this.tiles, this.pageLabel(track.first));
    }
    this.first = track.first;
    if (this.buttons[index - this.offset]) {
      if (!track.page && this.cursor !== index) this.actions.scroll();
      this.followSelection(index);
    }
    if (!this.landed) this.artwork.stage(this.layout, this.tiles, this.offset, this.total);
    if (this.rootPositions.length) {
      this.effects.backdrop(this.layout, this.tiles.concat(this.visibleRoots), this.positions.concat(this.rootPositions), true);
    } else this.effects.backdrop(this.layout, this.tiles, this.positions, true);
    if (this.landed) {
      this.grid.style.willChange = "";
      this.motion.follow(this.tiles, this.positions, this.first);
      if (this.current && this.pendingOffset < 0) this.showSelection();
    }
  }

  private followSelection(index: number) {
    const previous = this.buttons[this.cursor - this.offset];
    const next = this.buttons[index - this.offset];
    if (previous !== next || !next.hasAttribute("data-selected")) {
      previous?.removeAttribute("data-selected");
      next.setAttribute("data-selected", "");
      this.motion.select(previous, next);
      this.artwork.move(this.cursor, index, this.layout.rows);
      this.cursor = index;
    }
    this.focus();
  }

  private reuse(tiles: Tile[], offset: number) {
    return tiles.map((tile, i) => {
      const old = this.tiles[offset + i - this.offset];
      return old?.id === tile.id ? old : tile;
    });
  }

  private pageLabel(first: number) {
    const { pages, rows, columns } = this.layout;
    const size = rows * columns;
    return pages && this.total > size ? (first / size + 1) + " / " + Math.ceil(this.total / size) : "";
  }

  resize() {
    this.gestures.stop(false);
    this.scroll = undefined;
    this.layout = new Layout(this.settings, window.innerWidth, window.innerHeight, this.theme.settings.dock_on_top === true);
    this.dock.focus(-1);
  }

  get current() {
    return this.tiles[this.cursor - this.offset];
  }

  range(index: number, reset: boolean, expanded = this.expanded) {
    const { offset: first, limit } = this.layout.range(index, reset ? 0 : this.first, reset ? Infinity : this.total, expanded);
    const { rows, pages, flow, docket, settings } = this.layout;
    const buffer = pages || flow || docket || settings.columns ? 0 : rows * 2;
    const offset = Math.max(0, first - buffer);
    return { first, offset, limit: first - offset + limit + buffer };
  }

  arrange(title?: string) {
    this.node.toggleAttribute("data-moving", !!title);
    this.moving(title ? title + "    ·    A  Place      B  Cancel" : "");
  }

  show(heading: string, tiles: Tile[], offset: number, total: number, cursor: number, roots: Tile[] = [], parent = 0, first = offset, scroll = false) {
    const layout = this.layout;
    layout.apply(this.node);
    this.buttons[this.cursor - this.offset]?.removeAttribute("data-selected");
    this.gestures.stop(false);
    this.scroll = undefined;
    this.grid.style.transform = this.grid.style.willChange = "";
    if (!scroll) this.artwork.clear();
    this.tiles = scroll ? this.reuse(tiles, offset) : tiles;
    this.first = first;
    this.offset = offset;
    this.total = total;
    this.expanded = !!heading;
    this.roots = roots;
    this.parentIndex = parent;
    this.node.toggleAttribute("data-expanded", this.expanded);
    this.grid.style.left = first === offset ? "" : this.gutter + "px";
    const start = Math.max(0, parent - 1);
    const docket = layout.docket;
    this.visibleRoots = docket && heading ? roots.slice(start, start + docket.columns + 2) : [];
    flush(() => this.updatePage({ heading, layout, tiles: this.tiles, roots: this.visibleRoots, start, parent,
      single: layout.rows === 1 && !layout.dual && !docket && this.settings.presentation !== "split",
      clock24: this.settings.clock24, showTitles: this.settings.showTitles, pages: this.pageLabel(first) }));
    this.buttons = Array.from(this.grid.children) as HTMLElement[];
    this.rootPositions = docket ? Array.from(this.strip.children, (button, i) => docket.place(button as HTMLElement, start + i - parent, false)) : [];
    this.select(cursor, true, !scroll);
  }

  private get gutter() {
    const { gutter, rows, cell } = this.layout;
    return gutter - (this.first - this.offset) / rows * cell;
  }

  private focus() {
    const { rows, cell, gutter, top, tile, unit, shift } = this.layout;
    const i = this.cursor - this.offset;
    const [x, y, r] = this.positions[i] ?? [gutter + (Math.floor(i / rows) + 0.5) * cell, top + (i % rows + 0.5) * cell, tile / 2];
    this.effects.select(this.current ? [x, y + shift, r] : undefined, unit);
  }

  select(index: number, rebuild = false, immediate = false) {
    const previous = this.buttons[this.cursor - this.offset];
    previous?.removeAttribute("data-selected");
    if (!immediate) this.artwork.move(this.cursor, index, this.layout.rows);
    this.cursor = index;
    const next = this.buttons[index - this.offset];
    next?.setAttribute("data-selected", "");
    if (!immediate) this.motion.select(previous, next);
    const { docket, flow } = this.layout;
    const list = !!docket && this.expanded;
    if (rebuild || docket || flow) {
      const { rows, top, cell, tile } = this.layout;
      const gutter = this.gutter;
      this.positions = this.buttons.map((button, i) => docket || flow
        ? this.layout.place(button, list ? i : i + this.offset - index, list)
        : [gutter + (Math.floor(i / rows) + 0.5) * cell, top + (i % rows + 0.5) * cell, tile / 2, Math.abs(i + this.offset - index)]);
      const tiles = this.tiles.concat(this.visibleRoots);
      this.motion.place(this.layout, this.tiles, this.buttons, this.positions, this.first, (points, moving) => {
        this.effects.backdrop(this.layout, tiles, this.rootPositions.length ? points.concat(this.rootPositions) : points, moving || this.offset !== this.first);
      });
    }
    if (!this.node.hasAttribute("data-docked")) this.focus();
    if (rebuild && !immediate) this.artwork.stage(this.layout, this.tiles, this.offset, this.total);
    this.motion.settle(() => this.showSelection(), immediate);
  }

  private showSelection() {
    const item = this.current;
    this.effects.wallpaper(this.settings.presentation === "hero" ? item?.hero : undefined);
    flush(() => this.land(item));
    this.motion.caption(this.caption, item?.id ?? "");
    this.artwork.stage(this.layout, this.tiles, this.offset, this.total, this.cursor);
  }

  private navigate(direction: string) {
    const { docket } = this.layout;
    if (this.node.hasAttribute("data-moving")) {
      const index = this.layout.move(this.cursor, this.total, direction, this.expanded);
      if (index !== this.cursor) this.actions.move(index);
      return;
    }
    if (docket && this.expanded && direction === "up" && !this.cursor) return this.actions.back();
    if (docket && !this.expanded && direction === "down" && this.current?.folder) return this.actions.activate(this.current, this.cursor);
    if (docket && this.expanded && (direction === "left" || direction === "right")) {
      const index = this.parentIndex + (direction === "left" ? -1 : 1);
      if (this.roots[index]) this.actions.activate(this.roots[index], index);
      return;
    }
    const index = this.layout.move(this.cursor, this.total, direction, this.expanded);
    if (this.total && index !== this.cursor) {
      this.motion.settle();
      this.actions.move(index);
    }
  }

  preview() {
    const face = this.buttons[this.cursor - this.offset]?.querySelector(".face");
    if (!face) return;
    return { icon: face.cloneNode(true) as HTMLElement, origin: face.getBoundingClientRect() };
  }

  handle(action: InputAction) {
    this.stopScrolling();
    if (action.origin === "controller" && (action.type === "next" || action.type === "previous")) {
      if (action.type === "next") this.actions.notifications();
      else this.actions.accounts();
      return true;
    }
    const { rows, docket } = this.layout;
    const row = this.cursor % rows;
    const end = row === rows - 1 || this.cursor === this.total - 1;
    const dockBelow = this.expanded ? this.cursor >= this.total - 1 : !this.current?.folder;
    const edge = docket ? (action.direction === "up" ? !this.expanded : dockBelow)
      : !this.total || (action.direction === "up" ? row === 0 : end);
    if (!this.node.hasAttribute("data-moving") && this.dock.handle(action, edge)) return true;
    if (action.type === "details") this.actions.info();
    else if (action.type === "option") this.actions.edit();
    else if (action.type === "back") this.actions.back();
    else if (action.type === "activate" || action.type === "confirm") {
      if (this.current) this.actions.activate(this.current, this.cursor);
    } else {
      const key = action.type === "move" ? action.direction : action.type;
      if (!key) return false;
      this.navigate(key);
    }
    return true;
  }

  dispose() {
    this.gestures.dispose();
    this.scroll = undefined;
    this.artwork.clear();
    this.unmount();
    this.motion.dispose();
    this.effects.dispose();
    this.node.remove();
  }
}
