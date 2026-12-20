import { Color } from "../engine/color";
import { QObject, type Property } from "../engine/object";
import { Easing } from "./easing";

export type Track = { property: Property; from?: unknown; to?: unknown };
type Tickable = { tick(now: number): void };

/** Drives every running animation from one `requestAnimationFrame` loop. */
export class Animator {
  private static running = new Set<Tickable>();
  private static frame = 0;

  static add(animation: Tickable) {
    Animator.running.add(animation);
    Animator.frame ||= requestAnimationFrame(now => Animator.tick(now));
  }

  static remove(animation: Tickable) {
    Animator.running.delete(animation);
  }

  private static tick(now: number) {
    Animator.frame = 0;
    for (const animation of [...Animator.running]) animation.tick(now);
    if (Animator.running.size) Animator.frame = requestAnimationFrame(next => Animator.tick(next));
  }
}

/** Moves a value towards a target over a duration with an ease-out curve. */
export class Tween {
  private from = 0;
  private target = 0;
  private startedAt = 0;
  private duration = 0;

  constructor(private apply: (value: number) => void) {}

  to(from: number, target: number, duration: number) {
    Object.assign(this, { from, target, duration, startedAt: performance.now() });
    if (duration <= 0 || from === target) {
      Animator.remove(this);
      return this.apply(target);
    }
    Animator.add(this);
  }

  get destination() {
    return this.target;
  }

  tick(now: number) {
    const progress = Math.min(1, (now - this.startedAt) / this.duration);
    if (progress >= 1) Animator.remove(this);
    this.apply(this.from + (this.target - this.from) * (1 - (1 - progress) ** 2));
  }

  stop() {
    Animator.remove(this);
  }
}

export abstract class Animation extends QObject {
  static override readonly properties: typeof QObject.properties = { running: { type: "bool" }, paused: { type: "bool" }, loops: { type: "int", value: 1 }, alwaysRunToEnd: { type: "bool" } };
  static override readonly signals: typeof QObject.signals = { started: [], stopped: [], finished: [] };
  static override readonly methods: typeof QObject.methods = ["start", "stop", "restart", "pause", "resume", "complete"];
  static override readonly enums: typeof QObject.enums = { Infinite: -1 };
  implicit: Track[] = [];
  private startedAt = 0;
  private loop = 0;
  private ticking = false;

  abstract length(): number;
  abstract seek(elapsed: number): void;
  begin() {}
  end() {}

  override changed(name: string) {
    super.changed(name);
    if (name !== "running" || !this.completed) return;
    if (this.property("running")!.peek() && !this.ticking) this.start();
    else if (!this.property("running")!.peek() && this.ticking) this.stop();
  }

  override componentComplete() {
    super.componentComplete();
    if (this.property("running")!.peek() && !this.ticking) this.start();
  }

  start() {
    if (this.ticking) this.stop();
    this.begin();
    this.ticking = true;
    this.loop = 0;
    this.startedAt = performance.now();
    this.property("running")!.store(true);
    this.signal("started")!.emit();
    if (this.length() <= 0) return this.tick(this.startedAt);
    this.seek(0);
    Animator.add(this);
  }

  tick(now: number) {
    const length = this.length(), loops = this.property("loops")!.peek() as number, elapsed = now - this.startedAt;
    if (loops >= 0 && elapsed >= length * Math.max(1, loops)) {
      this.seek(length);
      this.finish();
      return;
    }
    const loop = length > 0 ? Math.floor(elapsed / length) : 0;
    if (loop !== this.loop) {
      this.loop = loop;
      this.begin();
    }
    this.seek(length > 0 ? elapsed % length : 0);
  }

  private finish() {
    this.halt();
    this.signal("finished")!.emit();
  }

  private halt() {
    this.ticking = false;
    Animator.remove(this);
    this.end();
    this.property("running")!.store(false);
    this.signal("stopped")!.emit();
  }

  stop() {
    if (this.ticking) this.halt();
  }

  restart() {
    this.start();
  }

  complete() {
    if (!this.ticking) return;
    this.seek(this.length());
    this.finish();
  }

  pause() {}
  resume() {}

  get active() {
    return this.ticking;
  }

  attachTo(target: QObject, name: string) {
    const property = target.property(name);
    if (!property) return;
    this.implicit = [{ property }];
    if (this.property("running")!.peek() || !this.property("running")!.binding) this.start();
  }

  override destroy() {
    this.stop();
    super.destroy();
  }
}
QObject.install(Animation);

/** `PropertyAnimation`, `NumberAnimation` and `ColorAnimation`. */
export class PropertyAnimation extends Animation {
  static override readonly properties: typeof QObject.properties = {
    target: { type: "var", value: null }, targets: { type: "list" }, property: { type: "string" }, properties: { type: "string" },
    from: { type: "var" }, to: { type: "var" }, duration: { type: "int", value: 250 },
  };
  static override readonly methods: typeof QObject.methods = ["easing"];
  private easingGroup: Easing | null = null;
  private tracks: Required<Track>[] = [];

  get easing() {
    return this.easingGroup ??= new Easing();
  }

  length() {
    return Math.max(0, this.property("duration")!.peek() as number);
  }

  private names() {
    return [this.property("property")!.peek(), ...String(this.property("properties")!.peek()).split(",")].map(name => String(name).trim()).filter(Boolean);
  }

  private targetObjects() {
    const target = this.property("target")!.peek() as QObject | null;
    return [...(target ? [target] : []), ...this.property("targets")!.peek() as QObject[]];
  }

  matches(track: Track) {
    const names = this.names(), targets = this.targetObjects();
    return (!names.length || names.includes(track.property.name)) && (!targets.length || targets.includes(track.property.owner));
  }

  private explicitTracks(): Track[] {
    return this.targetObjects().flatMap(target => this.names().map(name => target.property(name)).filter((property): property is Property => !!property).map(property => ({ property })));
  }

  override begin() {
    const from = this.property("from")!.peek(), to = this.property("to")!.peek();
    const tracks = this.implicit.length ? this.implicit : this.explicitTracks();
    this.tracks = tracks.map(track => ({
      property: track.property,
      from: from ?? track.from ?? track.property.peek(),
      to: to ?? track.to ?? track.property.peek(),
    }));
  }

  protected interpolate(from: unknown, to: unknown, progress: number) {
    if (typeof from === "number" && typeof to === "number") return from + (to - from) * progress;
    return progress >= 1 ? to : from;
  }

  seek(elapsed: number) {
    const length = this.length(), progress = this.easing.curve()(length > 0 ? Math.min(1, elapsed / length) : 1);
    for (const track of this.tracks) track.property.store(this.interpolate(track.from, track.to, progress));
  }

  override destroy() {
    this.easingGroup?.destroy();
    super.destroy();
  }
}
QObject.install(PropertyAnimation);

export class NumberAnimation extends PropertyAnimation {}
QObject.install(NumberAnimation);

export class ColorAnimation extends PropertyAnimation {
  protected override interpolate(from: unknown, to: unknown, progress: number) {
    return Color.mix(from, to, progress);
  }
}
QObject.install(ColorAnimation);

export class PauseAnimation extends Animation {
  static override readonly properties: typeof QObject.properties = { duration: { type: "int", value: 250 } };

  length() {
    return Math.max(0, this.property("duration")!.peek() as number);
  }

  seek() {}
}
QObject.install(PauseAnimation);

/** `SequentialAnimation` and `ParallelAnimation`. */
export class GroupAnimation extends Animation {
  static override readonly properties: typeof QObject.properties = { animations: { type: "list" } };
  protected readonly sequential: boolean = true;
  private begun = new Set<Animation>();

  private get children() {
    return this.property("animations")!.peek() as Animation[];
  }

  override adopt(child: QObject) {
    if (child instanceof Animation) this.property("animations")!.store([...this.children, child]);
    else super.adopt(child);
  }

  length() {
    const lengths = this.children.map(child => child.length());
    return this.sequential ? lengths.reduce((sum, length) => sum + length, 0) : Math.max(0, ...lengths);
  }

  override begin() {
    this.begun.clear();
    for (const child of this.children) child.implicit = this.implicit;
  }

  seek(elapsed: number) {
    let offset = 0;
    for (const child of this.children) {
      const length = child.length(), start = this.sequential ? offset : 0;
      offset += length;
      if (elapsed < start) break;
      if (!this.begun.has(child)) {
        this.begun.add(child);
        child.begin();
      }
      child.seek(Math.min(length, elapsed - start));
    }
  }

  override end() {
    for (const child of this.begun) child.end();
  }
}
QObject.install(GroupAnimation);

export class SequentialAnimation extends GroupAnimation {}
QObject.install(SequentialAnimation);

export class ParallelAnimation extends GroupAnimation {
  protected override readonly sequential = false;
}
QObject.install(ParallelAnimation);

/** `Behavior on <property>`: animates every later change of that property. */
export class Behavior extends QObject {
  static override readonly properties: typeof QObject.properties = { enabled: { type: "bool", value: true }, animation: { type: "var", value: null } };

  override adopt(child: QObject) {
    if (child instanceof Animation) this.property("animation")!.set(child);
    this.own(child);
  }

  attachTo(target: QObject, name: string) {
    const property = target.property(name);
    if (property) property.interceptor = value => this.run(property, value);
  }

  private run(property: Property, value: unknown) {
    const animation = this.property("animation")!.peek() as Animation | null;
    if (!animation || !this.property("enabled")!.peek()) return property.store(value);
    animation.stop();
    animation.implicit = [{ property, to: value }];
    animation.start();
  }
}
QObject.install(Behavior);
