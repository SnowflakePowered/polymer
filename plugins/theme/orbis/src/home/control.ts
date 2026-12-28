import { createEffect, createSignal } from "solid-js";
import { APPLICATIONS, HomeLayout, SLOTS, type Place } from "./layout";
import type { Direction } from "@polymer-fe/solid/navigation";
import { ANDROID } from "../app/platform";
import { Drift } from "./drift";
import { Glide, brake } from "./motion";
import { Peel } from "./peel";

export const CANVAS = { width: 960, height: 544, bar: 32 };
const HOLD_MS = 450, FLIP_MS = 650, OPEN_MS = 900, UNFOLD_MS = 280, SETTLE_MS = 1000, DWELL_MS = 450;
const MOUSE_SLOP = 6, TOUCH_SLOP = 14, FLICK = 0.35, ONTO = 48, INTO_FOLDER = 74, REACH = 120, EDGE = 56;
const EDIT_SCALE = 0.82;
export const FOLDER_SCALE = 0.75;
const MORE = { x: 62, radius: 27 };
export const FOLDER = { radius: 343, bubble: 70, push: 440, drop: 23, pitch: 380 };

/** Slot centers in Vita pixels from the middle of a page. */
export const SLOT_POSITIONS: readonly (readonly [number, number])[] = [
  [-232, -170], [0, -170], [232, -170],
  [-336, -13], [-112, -13], [112, -13], [336, -13],
  [-232, 142], [0, 142], [232, 142],
];

export const ROWS: readonly (readonly number[])[] = [[0, 1, 2], [3, 4, 5, 6], [7, 8, 9]];

export const nearestIn = (slots: readonly number[], slot: number) => {
  const away = (other: number) => Math.abs(SLOT_POSITIONS[other][0] - SLOT_POSITIONS[slot][0]);
  return [...slots].sort((a, b) => away(a) - away(b))[0] as number | undefined;
};

/** The slot a directional press leads to among `slots`, one row at a time. */
export function neighbor(slot: number, direction: Direction, slots: readonly number[]) {
  const row = ROWS.findIndex(line => line.includes(slot));
  if (direction === "left") return slots.filter(other => ROWS[row].includes(other) && other < slot).at(-1);
  if (direction === "right") return slots.find(other => ROWS[row].includes(other) && other > slot);
  const rows = direction === "up" ? ROWS.slice(0, row).reverse() : ROWS.slice(row + 1);
  return rows.map(line => nearestIn(line.filter(other => slots.includes(other)), slot)).find(other => other !== undefined);
}

export type Drop = Place & { onto: boolean };
export type Held = { item: string; from: Place; pointer: boolean };
type Press = { id: number; x: number; y: number; item: string | null; place: Place | null; axis: "x" | "y" | null; origin: number; at: number; touch: boolean; brief: boolean };

/** The home screen's camera, pages, edit mode, folders and pointer gestures. */
export class HomeControl {
  readonly layout = new HomeLayout();
  readonly scroll = new Glide(0);
  readonly folderScroll = new Glide(0);
  readonly camera = new Glide(0);
  readonly zoom = new Glide(0);
  readonly opening = new Glide(1);
  readonly unfold = new Glide(0);
  readonly settling = new Glide(1);
  readonly peel = new Peel(() => this.unit());
  readonly drift = new Drift(this);
  readonly pointer = createSignal<readonly [number, number]>([0, 0]);
  private readonly signals = {
    page: createSignal(0),
    folderPage: createSignal(0),
    areas: createSignal<readonly string[]>([]),
    view: createSignal(0),
    editing: createSignal(false),
    held: createSignal<Held | null>(null),
    drop: createSignal<Drop | null>(null),
    folder: createSignal<string | null>(null),
    unfolded: createSignal<string | null>(null),
    origin: createSignal<readonly [number, number]>([0, 0]),
    opened: createSignal<string | null>(null),
    peeled: createSignal<string | null>(null),
    unit: createSignal(HomeControl.measure()),
    height: createSignal(window.innerHeight),
  };
  readonly folderPage = this.signals.folderPage[0];
  readonly page = () => this.folder() ? this.folderPage() : this.signals.page[0]();
  readonly pageCount = () => {
    const folder = this.folder();
    return folder ? Math.max(1, Math.ceil(this.layout.slots(folder).length / SLOTS)) : this.pages.length;
  };
  private get vertical() { return this.folder() ? this.folderScroll : this.scroll; }
  private get stride() { return this.folder() ? FOLDER.pitch : this.pitch(); }
  readonly areas = this.signals.areas[0];
  readonly view = this.signals.view[0];
  readonly editing = this.signals.editing[0];
  readonly held = this.signals.held[0];
  readonly drop = this.signals.drop[0];
  readonly folder = this.signals.folder[0];
  /** The folder on screen, which outlasts `folder` while it closes. */
  readonly unfolded = this.signals.unfolded[0];
  /** Where the bubble being opened started, in Vita pixels from the middle of the window. */
  readonly origin = this.signals.origin[0];
  readonly opened = this.signals.opened[0];
  readonly peeled = this.signals.peeled[0];
  readonly unit = this.signals.unit[0];
  /** The window's height in Vita pixels, which is more than the canvas when the window is taller than a Vita. */
  readonly height = () => this.signals.height[0]() / this.unit();
  private press: Press | null = null;
  private hold: ReturnType<typeof setTimeout> | undefined;
  private flip: ReturnType<typeof setTimeout> | undefined;
  private dwell: ReturnType<typeof setTimeout> | undefined;
  private suppressed = false;

  constructor() {
    window.addEventListener("resize", this.resized);
    createEffect(this.pageCount, count => {
      if (this.folder() && this.folderPage() >= count) this.go(count - 1);
    });
  }

  dispose() {
    window.removeEventListener("resize", this.resized);
    clearTimeout(this.hold);
    clearTimeout(this.flip);
    clearTimeout(this.dwell);
  }

  private static measure() { return Math.min(window.innerHeight / CANVAS.height, window.innerWidth / CANVAS.width); }
  private width = window.innerWidth;
  /** A keyboard takes height from the window while a field is typed in, and the page keeps its size above it. */
  private readonly resized = () => {
    const typing = window.innerWidth === this.width && document.activeElement instanceof HTMLInputElement;
    if (!typing || HomeControl.measure() > this.unit()) this.signals.unit[1](HomeControl.measure());
    this.width = window.innerWidth;
    this.signals.height[1](window.innerHeight);
  };
  private get center() { return this.height() / 2 + (this.folder() ? FOLDER.drop : CANVAS.bar / 2 * (1 - this.zoom.value())); }

  get pages() { return this.layout.state.pages; }
  readonly scale = () => 1 - (1 - EDIT_SCALE) * this.zoom.value();
  readonly pitch = () => this.height() * (1 - this.zoom.value()) + 428 * this.zoom.value();
  readonly area = () => this.areas()[this.view() - 1];
  readonly container = () => this.folder() ?? this.pages[this.page()]?.id ?? "";

  go(page: number) {
    const target = Math.max(0, Math.min(this.pageCount() - 1, page));
    const selected = this.folder() ? this.signals.folderPage : this.signals.page;
    selected[1](target);
    this.vertical.to(target);
    return target === page;
  }

  look(view: number) {
    if (this.editing()) return false;
    if (this.folder()) this.enter(null);
    const target = Math.max(0, Math.min(this.areas().length, view));
    this.signals.view[1](target);
    this.camera.to(target);
    return target === view;
  }

  remove(paths: ReadonlySet<string>) {
    const current = this.area();
    const remaining = this.signals.areas[1](areas => areas.filter(path => !paths.has(path)));
    const view = current ? remaining.indexOf(current) + 1 : 0;
    this.signals.view[1](view);
    this.camera.jump(view);
  }

  /** Opens a game's LiveArea to the right of the home screen, or returns to it. */
  open(path: string) {
    const index = this.areas().indexOf(path);
    if (index >= 0) return void this.look(index + 1);
    this.start(path);
    this.signals.folder[1](null);
    this.signals.unfolded[1](null);
    this.unfold.jump(0);
    this.signals.areas[1](areas => [path, ...areas]);
    this.signals.opened[1](path);
    this.opening.jump(0);
    this.opening.run(1, OPEN_MS, () => this.signals.opened[1](null));
    this.signals.view[1](1);
    this.camera.to(1);
  }

  /** Peels the current LiveArea away and closes it. */
  close(finished: (path: string) => void) {
    const path = this.area();
    if (!path || this.peeled() || this.opened()) return;
    this.signals.peeled[1](path);
    this.peel.turn(() => {
      const view = this.view() - 1;
      this.signals.view[1](view);
      this.camera.to(view, () => {
        this.signals.areas[1](areas => areas.filter(area => area !== path));
        this.signals.peeled[1](null);
        this.peel.reset();
        finished(path);
      });
    });
  }

  edit(editing: boolean) {
    if (editing && (this.view() || this.folder() === APPLICATIONS)) return;
    if (editing !== this.editing()) {
      this.settling.jump(0);
      this.settling.run(1, SETTLE_MS);
    }
    this.signals.editing[1](editing);
    this.zoom.to(editing ? 1 : 0);
    if (editing) return;
    this.release();
    this.layout.removeEmptyPages();
    this.go(this.page());
  }

  enter(folder: string | null) {
    if (folder) {
      this.start(folder);
      this.signals.folderPage[1](0);
      this.folderScroll.jump(0);
      if (folder === APPLICATIONS && this.editing()) this.edit(false);
      this.signals.unfolded[1](folder);
    }
    this.signals.folder[1](folder);
    this.unfold.run(folder ? 1 : 0, UNFOLD_MS, () => { if (!this.folder()) this.signals.unfolded[1](null); }, brake);
  }

  private start(item: string) {
    const place = this.layout.find(item);
    if (!place || place.container !== this.container()) return void this.signals.origin[1]([0, 0]);
    const [x, y] = this.middle(place);
    this.signals.origin[1]([x - window.innerWidth / 2 / this.unit(), y - this.height() / 2]);
  }

  carry(item: string, pointer = false) {
    const from = this.layout.find(item);
    if (from) this.signals.held[1]({ item, from, pointer });
  }

  release() {
    clearTimeout(this.flip);
    this.flip = undefined;
    this.signals.held[1](null);
    this.aim(null);
  }

  put(place: Place, onto: boolean) {
    const held = this.held();
    if (!held) return;
    const occupied = this.layout.slots(place.container)[place.slot];
    if (onto && occupied && this.layout.group(held.item, place, "New folder")) return this.release();
    if (occupied && held.from.container === place.container) this.layout.swap(held.item, place);
    else this.layout.place(held.item, place);
    this.release();
  }

  /** Marks where the held bubble would land. Folders take it at once; other bubbles make way, and form a folder with it if it stays. */
  private aim(next: Drop | null) {
    const current = this.drop(), target = next && this.layout.slots(next.container)[next.slot];
    const waits = !!next?.onto && !!target && !HomeLayout.isFolder(target);
    const same = !!next && !!current && next.container === current.container && next.slot === current.slot;
    if (waits && same && (current.onto || this.dwell)) return;
    clearTimeout(this.dwell);
    this.dwell = undefined;
    this.signals.drop[1](waits ? { ...next, onto: false } : next);
    if (waits) this.dwell = setTimeout(() => { this.dwell = undefined; this.signals.drop[1](next); }, DWELL_MS);
  }

  /** The center of a point `offset` to the right of the slot at `place`, in Vita pixels. */
  private middle(place: Place, offset = 0) {
    const folder = HomeLayout.isFolder(place.container), scale = folder ? FOLDER_SCALE : this.scale(), [x, y] = SLOT_POSITIONS[place.slot % SLOTS];
    const page = folder ? (Math.floor(place.slot / SLOTS) - this.folderScroll.value()) * FOLDER.pitch : (this.pages.findIndex(({ id }) => id === place.container) - this.scroll.value()) * this.pitch();
    return [window.innerWidth / 2 / this.unit() + (x + offset) * scale, this.center + page + y * scale] as const;
  }

  /** The center and radius of the options button of the bubble at `place`, in Vita pixels. */
  options(place: Place) {
    if (place.container === APPLICATIONS) return { at: this.middle(place), reach: FOLDER.bubble * FOLDER_SCALE };
    return { at: this.middle(place, MORE.x), reach: MORE.radius * (HomeLayout.isFolder(place.container) ? FOLDER_SCALE : this.scale()) };
  }

  addPage(index: number) {
    this.layout.addPage(index);
    this.go(index);
  }

  /** The slot under a point, and whether the point is on its bubble rather than beside it. */
  private hit(x: number, y: number): Drop | null {
    const unit = this.unit(), container = this.container(), scale = this.folder() ? FOLDER_SCALE : this.scale();
    const px = (x - window.innerWidth / 2) / unit / scale, py = (y / unit - this.center) / scale;
    let best: Drop | null = null, nearest = REACH;
    for (let slot = 0; slot < SLOTS; slot++) {
      const distance = Math.hypot(px - SLOT_POSITIONS[slot][0], py - SLOT_POSITIONS[slot][1]);
      if (distance >= nearest) continue;
      nearest = distance;
      const index = slot + (this.folder() ? this.folderPage() * SLOTS : 0);
      const item = this.layout.slots(container)[index];
      best = { container, slot: index, onto: item !== APPLICATIONS && distance < (HomeLayout.isFolder(item) ? INTO_FOLDER : ONTO) };
    }
    return best;
  }

  down(event: PointerEvent, showMenu: (item: string) => void) {
    this.suppressed = false;
    if (event.button !== 0 || this.opened() || this.peeled()) return;
    const target = event.target as Element | null;
    if (target?.closest("[data-still]")) return;
    const item = target?.closest("[data-item]")?.getAttribute("data-item") ?? null;
    this.press = { id: event.pointerId, x: event.clientX, y: event.clientY, item, place: item ? this.layout.find(item) ?? null : null, axis: null, origin: 0, at: performance.now(), touch: ANDROID || event.pointerType === "touch", brief: false };
    this.pointer[1]([event.clientX, event.clientY]);
    clearTimeout(this.hold);
    if (!this.view()) this.hold = setTimeout(() => this.lift(showMenu), HOLD_MS);
  }

  private lift(showMenu: (item: string) => void) {
    const press = this.press;
    if (!press || press.axis) return;
    this.suppressed = true;
    if (this.folder() === APPLICATIONS) {
      this.press = null;
      if (press.item) showMenu(press.item);
      return;
    }
    this.edit(true);
    if (press.item) this.carry(press.item, true);
  }

  readonly move = (event: PointerEvent) => {
    const press = this.press;
    if (!press || event.pointerId !== press.id) return;
    this.pointer[1]([event.clientX, event.clientY]);
    if (this.held()?.pointer) return this.drag(event.clientX, event.clientY);
    const dx = event.clientX - press.x, dy = event.clientY - press.y;
    if (!press.axis && !this.claim(press, dx, dy)) return;
    if (press.axis === "x") this.camera.jump(Math.max(-0.12, Math.min(this.areas().length + 0.12, press.origin - dx / window.innerWidth)));
    else if (press.axis === "y") this.vertical.jump(Math.max(-0.12, Math.min(this.pageCount() - 0.88, press.origin - dy / this.unit() / this.stride)));
  };

  private claim(press: Press, dx: number, dy: number) {
    if (Math.hypot(dx, dy) < (press.touch ? TOUCH_SLOP : MOUSE_SLOP)) return false;
    clearTimeout(this.hold);
    this.suppressed = true;
    const vertical = Math.abs(dy) >= Math.abs(dx);
    const paging = this.folder() && vertical && this.pageCount() > 1;
    if (press.item && this.folder() !== APPLICATIONS && (this.editing() || !press.touch && !paging)) {
      press.brief = !this.editing();
      this.edit(true);
      this.carry(press.item, true);
      return false;
    }
    if (this.folder() && !paging) { this.press = null; return false; }
    press.axis = vertical ? "y" : "x";
    if (press.axis === "x" ? this.editing() || !this.areas().length : !!this.view()) { this.press = null; return false; }
    press.origin = press.axis === "x" ? this.camera.value() : this.vertical.value();
    return true;
  }

  private drag(x: number, y: number) {
    const unit = this.unit();
    const outside = Math.hypot(x - window.innerWidth / 2, y - window.innerHeight / 2) / unit > FOLDER.radius;
    if (this.folder() && outside) this.enter(null);
    const drop = this.hit(x, y), held = this.held()!;
    this.aim(drop && this.layout.slots(drop.container)[drop.slot] === held.item ? null : drop);
    const direction = y / unit < EDGE ? -1 : y > window.innerHeight - EDGE * unit ? 1 : 0;
    if (!direction) { clearTimeout(this.flip); this.flip = undefined; return; }
    this.flip ??= setTimeout(() => {
      this.flip = undefined;
      this.aim(null);
      if (!this.go(this.page() + direction) && direction > 0 && !this.folder()) this.addPage(this.pages.length);
    }, FLIP_MS);
  }

  readonly up = (event: PointerEvent) => {
    const press = this.press;
    clearTimeout(this.hold);
    setTimeout(() => { this.suppressed = false; }, 60);
    if (!press || event.pointerId !== press.id) return;
    this.press = null;
    if (this.held()?.pointer) {
      const drop = this.drop();
      if (drop) this.put(drop, drop.onto);
      else this.release();
      if (press.brief) this.edit(false);
      return;
    }
    if (!press.axis) return;
    const travel = press.axis === "x" ? (press.x - event.clientX) / window.innerWidth : (press.y - event.clientY) / this.unit() / this.stride;
    const speed = travel / Math.max(0.05, (performance.now() - press.at) / 1000);
    const step = Math.abs(travel) > 0.4 || Math.abs(speed) > FLICK && Math.abs(travel) > 0.04 ? Math.sign(travel) : 0;
    if (press.axis === "x") this.look(Math.round(press.origin) + step);
    else this.go(Math.round(press.origin) + step);
  };

  readonly cancel = () => {
    clearTimeout(this.hold);
    if (this.held()?.pointer) this.release();
    if (this.press?.brief) this.edit(false);
    this.press = null;
    this.go(this.page());
    if (!this.folder()) this.look(this.view());
  };

  /** Swallows the click that ends a drag or a hold. */
  readonly click = (event: Event) => {
    if (!this.suppressed) return;
    this.suppressed = false;
    event.stopPropagation();
    event.preventDefault();
  };
}
