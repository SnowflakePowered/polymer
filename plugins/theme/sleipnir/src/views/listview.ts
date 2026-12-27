import { Tween } from "../animation/animation";
import { QObject } from "../engine/object";
import { Cell, Effect } from "../engine/reactive";
import { Flick, type FlickHost } from "../items/flick";
import type { Item } from "../items/item";
import { GridLayout } from "../items/layouts";
import { KEYS, KeyEvent, Keys } from "../input/keys";
import { QmlComponent } from "../engine/builder";
import { ItemModel } from "../models/listmodel";
import { ViewSection } from "./section";
import { ItemView, ViewAttached } from "./view";

/** QtQuick `ListView` with uniform delegate sizes taken from the first delegate. */
export class ListView extends ItemView implements FlickHost {
  static override readonly properties: typeof QObject.properties = {
    orientation: { type: "int", value: 2 }, spacing: { type: "real" }, contentX: { type: "real" }, contentY: { type: "real" },
    horizontalVelocity: { type: "real" }, verticalVelocity: { type: "real" },
    contentWidth: { type: "real" }, contentHeight: { type: "real" }, originX: { type: "real" }, originY: { type: "real" }, highlightMoveVelocity: { type: "real", value: 400 },
    header: { type: "Component", value: null }, footer: { type: "Component", value: null }, headerItem: { type: "var", value: null }, footerItem: { type: "var", value: null }, highlightFollowsCurrentItem: { type: "bool", value: true }, highlightResizeDuration: { type: "real", value: -1 }, highlightResizeVelocity: { type: "real", value: 400 },
    displayMarginBeginning: { type: "real" }, displayMarginEnd: { type: "real" }, boundsBehavior: { type: "int" }, layoutDirection: { type: "int" },
    verticalLayoutDirection: { type: "int" }, dragging: { type: "bool" }, flickDeceleration: { type: "real", value: 1500 }, maximumFlickVelocity: { type: "real", value: 2500 }, atYBeginning: { type: "bool", value: true }, atYEnd: { type: "bool" }, atXBeginning: { type: "bool", value: true }, atXEnd: { type: "bool" },
  };
  static override readonly signals: typeof QObject.signals = { movementStarted: [], movementEnded: [], flickStarted: [], flickEnded: [], dragStarted: [], dragEnded: [] };
  static override readonly methods: typeof QObject.methods = [...ItemView.methods, "section"];
  static override readonly enums: typeof QObject.enums = { Horizontal: 1, Vertical: 2, StopAtBounds: 0, DragOverBounds: 1, OvershootBounds: 2, DragAndOvershootBounds: 3 };
  protected readonly attachedName: string = "ListView";
  protected readonly scroll = new Cell(0);
  private readonly tween = new Tween(value => this.scroll.write(value));
  private readonly follow = new Effect(() => this.track(), "follow");
  private followed = -1;
  private sizes = new Map<number, number>();
  private extents: [number, number][] = [];
  private readonly selectedStart = new Cell<number | null>(null);
  private readonly flicker = new Flick(this);
  private sections: ViewSection | null = null;

  constructor() {
    super();
    this.node.style.setProperty("pointer-events", "auto");
    this.node.addEventListener("wheel", event => {
      if (this.wheel(event as WheelEvent)) event.stopPropagation();
    });
  }

  static attach(object: QObject) {
    return ViewAttached.find(object, "ListView");
  }

  get section() {
    if (!this.sections) this.own(this.sections = new ViewSection());
    return this.sections;
  }

  flickEnabled() {
    return this.enabled && !!this.property("interactive")!.peek();
  }

  flickAxes(): readonly [boolean, boolean] {
    return this.vertical ? [false, true] : [true, false];
  }

  flickPosition(): readonly [number, number] {
    const scroll = this.scroll.peek();
    return this.vertical ? [0, scroll] : [scroll, 0];
  }

  flickLimit(): readonly [number, number] {
    const [leading, trailing] = this.margins();
    const limit = Math.max(0, (this.property(this.vertical ? "contentHeight" : "contentWidth")!.peek() as number) + leading + trailing - this.viewport()) || 0;
    return this.vertical ? [0, limit] : [limit, 0];
  }

  flickDecay() {
    return this.property("flickDeceleration")!.peek() as number;
  }

  flickMaximum() {
    return this.property("maximumFlickVelocity")!.peek() as number;
  }

  flickTo(x: number, y: number) {
    this.tween.stop();
    this.scroll.write(this.vertical ? y : x);
  }

  override changed(name: string) {
    if (name === "contentX" || name === "contentY") Cell.untracked(() => {
      if (name !== (this.vertical ? "contentY" : "contentX")) return;
      const value = this.read<number>(name), origin = this.read<number>(this.vertical ? "originY" : "originX");
      const leading = this.margins()[0];
      if (!Number.isFinite(value) || value === this.scroll.peek() - leading + origin) return;
      const offset = value - origin + leading;
      this.tween.to(offset, offset, 0);
    });
    super.changed(name);
  }

  flickRelease(velocityX: number, velocityY: number, start: readonly [number, number]) {
    const snap = this.property("snapMode")!.peek() as number, mode = this.rangeMode();
    const count = this.property("count")!.peek() as number;
    if (!snap && mode !== 2 || !count) return false;
    const velocity = this.vertical ? velocityY : velocityX, current = this.scroll.peek();
    if (this.navigateHeader(current - start[1])) return true;
    const projected = current + Math.sign(velocity) * velocity * velocity / (2 * this.flickDecay());
    const origin = mode === 2 ? Math.max(0, this.currentIndex) : this.nearest(current), step = this.perLine();
    const index = Math.max(0, Math.min(count - 1, snap === 2 ? Math.max(origin - step, Math.min(origin + step, this.nearest(projected))) : this.nearest(projected)));
    if (mode === 2) {
      this.property("currentIndex")!.set(index);
      return true;
    }
    const limit = this.flickLimit()[this.vertical ? 1 : 0];
    const target = index === 0 && mode === 0 && projected < this.decoration("header").size / 2 ? 0 : this.start(index) - this.align();
    this.tween.to(current, Math.max(0, Math.min(limit, target)), 250);
    return true;
  }

  private align() {
    return this.rangeMode() ? this.property("preferredHighlightBegin")!.peek() as number : 0;
  }

  protected rangeMode() {
    const begin = this.property("preferredHighlightBegin")!.get() as number, end = this.property("preferredHighlightEnd")!.get() as number;
    return begin <= end ? this.property("highlightRangeMode")!.get() as number : 0;
  }

  private start(index: number) {
    const perLine = this.perLine();
    return perLine === 1 ? this.extents[index]?.[0] ?? 0 : this.decoration("header").size + Math.floor(index / perLine) * this.stride()[1];
  }

  private nearest(position: number) {
    const target = position + this.align(), perLine = this.perLine();
    if (perLine > 1) return Math.max(0, Math.round((target - this.decoration("header").size) / this.stride()[1])) * perLine;
    let best = 0;
    this.extents.forEach(([start], index) => {
      if (Math.abs(start - target) < Math.abs(this.extents[best][0] - target)) best = index;
    });
    return best;
  }

  private wheel(event: WheelEvent) {
    if (!this.flickEnabled()) return false;
    const vertical = this.vertical, scale = event.deltaMode === 1 ? 40 : 1, delta = (vertical ? event.deltaY || event.deltaX : event.deltaX || event.deltaY) * scale;
    if (this.navigateHeader(delta)) return true;
    const current = this.scroll.peek(), next = Math.max(0, Math.min(this.flickLimit()[vertical ? 1 : 0], current + delta));
    if (!Number.isFinite(next) || next === current) return false;
    this.flicker.cancel();
    this.flickTo(vertical ? 0 : next, vertical ? next : 0);
    return true;
  }

  private navigateHeader(delta: number) {
    if (!delta || !this.vertical || !this.read("header") || this.read<number>("snapMode") !== 1 || this.rangeMode()) return false;
    const keys = this.attachments.get("Keys") as Keys | undefined;
    if (!keys?.signal(delta > 0 ? "downPressed" : "upPressed")?.connected) return false;
    const event = new KeyEvent(delta > 0 ? KEYS.Down : KEYS.Up, "", false);
    keys.deliver(event, "pressed");
    return event.accepted;
  }

  protected get vertical() {
    return this.property("orientation")!.get() !== 1;
  }

  protected perLine() {
    return 1;
  }

  protected place(item: Item, index: number, offset: number) {
    if (this.vertical && !item.explicit("width") && !item.implicitWidth && item.children.some(child => child instanceof GridLayout && child.anchors.fill === item)) {
      item.property("width")!.bind(() => item.implicitWidth || this.width, "delegate width");
    }
    const mirrored = !this.vertical && this.property("layoutDirection")!.peek() === 1;
    item.property(this.vertical ? "y" : "x")!.store(mirrored ? this.width - offset - item.width : offset);
  }

  protected margins(): [number, number] {
    const [leading, trailing] = this.vertical ? ["topMargin", "bottomMargin"] : ["leftMargin", "rightMargin"];
    return [this.property(leading)!.get() as number, this.property(trailing)!.get() as number];
  }

  protected viewport() {
    return this.property(this.vertical ? "height" : "width")!.get() as number;
  }

  protected stride(): [number, number] {
    const probe = this.pool.values().next().value ?? Cell.untracked(() => this.ensure(Math.max(0, this.currentIndex)));
    const size = probe ? probe.property(this.vertical ? "height" : "width")!.get() as number : 0;
    return [size, Math.max(1, size + (this.property("spacing")!.get() as number))];
  }

  private decoration(name: "header" | "footer") {
    const component = this.property(name)!.get(), slot = this.property(`${name}Item`)!;
    if (!slot.peek() && component instanceof QmlComponent) Cell.untracked(() => slot.store(component.create(this.delegateParent)));
    const item = slot.get() as Item | null;
    return { item, size: item ? item.property(this.vertical ? "height" : "width")!.get() as number : 0 };
  }

  private measure(count: number, scroll: number, viewport: number, keep: Set<number>) {
    const spacing = this.property("spacing")!.get() as number, name = this.vertical ? "height" : "width";
    const model = this.property("model")!.get(), all = model instanceof ItemModel, estimate = this.stride()[0], extents: [number, number][] = [];
    const keys = this.section.keys(model, count), cache = Math.max(0, this.property("cacheBuffer")!.get() as number), low = scroll - cache, high = scroll + viewport + cache;
    let offset = this.decoration("header").size;
    for (let index = 0; index < count; index++) {
      offset = this.section.head(index, keys, offset, [low, high], this.delegateParent, name);
      const known = this.sizes.get(index) ?? estimate, visible = all || offset + known >= low && offset <= high;
      const item = visible ? Cell.untracked(() => this.ensure(index)) as Item | null : null;
      const size = item ? item.property(name)!.get() as number : known;
      if (item) {
        keep.add(index);
        this.sizes.set(index, size);
        if (keys) Cell.untracked(() => Object.assign(item.attachments.get(this.attachedName)!, { section: keys[index], previousSection: keys[index - 1] ?? "", nextSection: keys[index + 1] ?? "" }));
      }
      extents.push([offset, size]);
      offset += size + spacing;
    }
    return extents;
  }

  private grid(count: number, scroll: number, viewport: number, perLine: number) {
    const [, stride] = this.stride(), keep = new Set<number>();
    const header = this.decoration("header").size;
    scroll -= header;
    const first = Math.max(0, Math.floor(scroll / stride) * perLine), last = Math.min(count - 1, (Math.floor((scroll + viewport) / stride) + 1) * perLine - 1);
    for (let index = first; index <= last; index++) {
      keep.add(index);
      const item = Cell.untracked(() => this.ensure(index)) as Item | null;
      if (item) Cell.untracked(() => this.place(item, index, Math.floor(index / perLine) * stride - scroll));
    }
    return { keep, length: header + Math.ceil(count / perLine) * stride };
  }

  private row(count: number, scroll: number, viewport: number) {
    const keep = new Set<number>(), extents = this.measure(count, scroll, viewport, keep), last = extents[extents.length - 1];
    this.extents = extents;
    if (this.rangeMode() === 2) this.selectedStart.write(extents[this.currentIndex]?.[0] ?? null);
    Cell.untracked(() => {
      for (const index of keep) this.place(this.pool.get(index)!, index, extents[index][0] - scroll);
    });
    this.section.place(scroll, this.delegateParent, this.vertical ? "height" : "width");
    return { keep, length: last[0] + last[1] };
  }

  protected layout() {
    const count = this.property("count")!.get() as number;
    this.property("delegate")!.get();
    if (!count) return Cell.untracked(() => {
      this.selectedStart.write(null);
      this.release(new Set());
      this.sections?.clear();
    });
    const scroll = this.scroll.read() - this.margins()[0], viewport = this.viewport(), perLine = this.perLine();
    const { keep, length } = perLine > 1 ? this.grid(count, scroll, viewport, perLine) : this.row(count, scroll, viewport);
    const header = this.decoration("header"), footer = this.decoration("footer");
    Cell.untracked(() => {
      if (header.item) header.item.property(this.vertical ? "y" : "x")!.store(-scroll);
      if (footer.item) footer.item.property(this.vertical ? "y" : "x")!.store(length - scroll);
      this.release(keep);
      this.property(this.vertical ? "contentHeight" : "contentWidth")!.store(length + footer.size);
      const origin = header.size ? -header.size : 0;
      this.property(this.vertical ? "originY" : "originX")!.store(origin);
      this.property(this.vertical ? "contentY" : "contentX")!.store(scroll + origin);
    });
  }

  protected override clear() {
    super.clear();
    this.sections?.clear();
    this.sizes.clear();
    this.extents = [];
  }

  protected target(index: number, from: number) {
    const current = Number.isFinite(from) ? from : 0, [size, stride] = this.stride(), viewport = this.viewport(), mode = this.rangeMode();
    const perLine = this.perLine(), header = this.decoration("header").size;
    if (index < perLine && mode === 0 && header > 0 && header < viewport) return 0;
    const begin = this.property("preferredHighlightBegin")!.get() as number, end = this.property("preferredHighlightEnd")!.get() as number;
    const extent = perLine === 1 ? this.extents[index] : undefined, last = perLine === 1 ? this.extents[this.extents.length - 1] : undefined;
    const start = extent ? extent[0] : header + Math.floor(index / perLine) * stride, finish = start + (extent ? extent[1] : size);
    let target = current;
    if (mode === 2) target = start - begin;
    else if (mode === 1 && end > begin) target = start - current < begin ? start - begin : finish - current > end ? finish - end : current;
    else target = start < current ? start : finish > current + viewport ? finish - viewport : current;
    if (mode === 2) return Number.isFinite(target) ? target : 0;
    const total = last ? last[0] + last[1] : header + Math.ceil(this.property("count")!.get() as number / perLine) * stride - (this.property("spacing")!.get() as number);
    return Math.max(0, Math.min(target, total - viewport)) || 0;
  }

  private track() {
    const strict = this.rangeMode() === 2 && this.perLine() === 1;
    const start = strict ? this.selectedStart.read() : null;
    const index = start === null ? this.currentIndex : this.property("currentIndex")!.peek() as number;
    if (index < 0) return;
    const current = this.scroll.peek(), target = start === null ? this.target(index, this.tween.destination) : start - this.align();
    const duration = this.property("highlightMoveDuration")!.get() as number, distance = Math.abs(target - current);
    const animate = this.completed && this.followed >= 0 && this.followed !== index;
    this.followed = index;
    Cell.untracked(() => this.tween.to(current, target, animate ? duration >= 0 ? duration : distance / (this.property("highlightMoveVelocity")!.peek() as number) * 1000 : 0));
  }

  protected moveTo(index: number, animate: boolean) {
    if (!animate) this.tween.to(this.scroll.peek(), this.target(index, this.scroll.peek()), 0);
  }

  override componentComplete() {
    super.componentComplete();
    this.follow.evaluate();
  }

  override keyPressed(event: KeyEvent) {
    if (!this.property("keyNavigationEnabled")!.peek()) return;
    const vertical = this.vertical, wraps = !!this.property("keyNavigationWraps")!.peek();
    const back = vertical ? KEYS.Up : KEYS.Left, forward = vertical ? KEYS.Down : KEYS.Right;
    if (event.key === back || event.key === forward) event.accepted = this.step(event.key === back ? -1 : 1, wraps);
  }

  override destroy() {
    this.flicker.stop();
    this.follow.dispose();
    this.tween.stop();
    super.destroy();
  }
}
QObject.install(ListView);
