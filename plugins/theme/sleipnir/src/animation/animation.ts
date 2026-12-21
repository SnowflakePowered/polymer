import { Color } from "../engine/color";
import { QObject, type Property } from "../engine/object";
import { Easing } from "./easing";

export type Track = { property: Property; from?: unknown; to?: unknown };
type Tickable = { tick(now: number): void };

/** Drives every running animation from one `requestAnimationFrame` loop. */
export class Animator {
  private static running = new Set<Tickable>();
  private static frame = 0;
  private static last = -Infinity;

  static add(animation: Tickable) {
    Animator.running.add(animation);
    Animator.frame ||= requestAnimationFrame(now => Animator.tick(now));
  }

  static remove(animation: Tickable) {
    Animator.running.delete(animation);
  }

  private static tick(now: number) {
    Animator.frame = 0;
    if (now - Animator.last >= 15) {
      Animator.last = now;
      for (const animation of [...Animator.running]) animation.tick(now);
    }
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
  covers(_track: Track) {
    return false;
  }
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
  protected tracks: Required<Track>[] = [];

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

  override covers(track: Track) {
    return this.matches(track);
  }

  private explicitTracks(): Track[] {
    return this.targetObjects().flatMap(target => this.names().map(name => target.property(name)).filter((property): property is Property => !!property).map(property => ({ property })));
  }

  override begin() {
    const from = this.property("from")!.peek(), to = this.property("to")!.peek();
    const implicit = this.implicit.filter(track => this.matches(track)), tracks = implicit.length ? implicit : this.explicitTracks();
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

/** `SmoothedAnimation`: eases towards its target, taking `duration` or the time `velocity` allows, whichever is shorter. */
export class SmoothedAnimation extends NumberAnimation {
  static override readonly properties: typeof QObject.properties = {
    velocity: { type: "real", value: 200 }, duration: { type: "int", value: -1 }, reversingMode: { type: "int" }, maximumEasingTime: { type: "int", value: -1 },
  };
  static override readonly enums: typeof QObject.enums = { Eased: 0, Immediate: 1, Sync: 2 };
  private distance = 0;

  constructor() {
    super();
    this.easing.property("type")!.store(Easing.enums.InOutQuad);
  }

  override begin() {
    super.begin();
    this.distance = Math.max(0, ...this.tracks.map(track => Math.abs(Number(track.to) - Number(track.from)) || 0));
  }

  override length() {
    const duration = this.property("duration")!.peek() as number, velocity = this.property("velocity")!.peek() as number;
    const length = Math.min(velocity > 0 ? this.distance / velocity * 1000 : Infinity, duration >= 0 ? duration : Infinity);
    return Number.isFinite(length) ? length : 0;
  }
}
QObject.install(SmoothedAnimation);

/** `SpringAnimation`: follows its target like a damped spring, simulated ahead in Qt's 16ms steps. */
export class SpringAnimation extends NumberAnimation {
  static override readonly properties: typeof QObject.properties = {
    spring: { type: "real" }, damping: { type: "real" }, mass: { type: "real", value: 1 }, epsilon: { type: "real", value: 0.01 },
    velocity: { type: "real" }, modulus: { type: "real" },
  };
  private paths: number[][] = [];

  override begin() {
    super.begin();
    this.paths = this.tracks.map(track => this.simulate(Number(track.from) || 0, Number(track.to) || 0));
  }

  private simulate(from: number, to: number) {
    const [spring, damping, mass, epsilon, limit] = ["spring", "damping", "mass", "epsilon", "velocity"].map(name => this.property(name)!.peek() as number);
    const path = [from];
    let value = from, velocity = 0;
    while (path.length < 2000 && (Math.abs(velocity) >= epsilon || Math.abs(to - value) >= epsilon)) {
      velocity = spring > 0 ? velocity + (spring * (to - value) - damping * velocity) / Math.max(mass, 0.0001) : Math.sign(to - value) * limit;
      if (limit > 0) velocity = Math.max(-limit, Math.min(limit, velocity));
      value = spring > 0 || Math.abs(to - value) > Math.abs(velocity * 0.016) ? value + velocity * 0.016 : to;
      path.push(value);
    }
    path.push(to);
    return path;
  }

  override length() {
    return Math.max(0, ...this.paths.map(path => path.length - 1)) * 16;
  }

  override seek(elapsed: number) {
    this.tracks.forEach((track, index) => {
      const path = this.paths[index] ?? [], step = Math.min(path.length - 1, Math.floor(elapsed / 16));
      if (path.length) track.property.store(path[step]);
    });
  }
}
QObject.install(SpringAnimation);

/** `RotationAnimation`: a `NumberAnimation` on `rotation` that turns in the requested direction. */
export class RotationAnimation extends NumberAnimation {
  static override readonly properties: typeof QObject.properties = { direction: { type: "int" }, property: { type: "string", value: "rotation" } };
  static override readonly enums: typeof QObject.enums = { Numerical: 0, Clockwise: 1, Counterclockwise: 2, Shortest: 3 };

  override begin() {
    super.begin();
    const direction = this.property("direction")!.peek() as number;
    for (const track of this.tracks) {
      const from = Number(track.from) || 0, to = Number(track.to) || 0, turn = ((to - from) % 360 + 360) % 360;
      if (direction === 1) track.to = from + turn;
      else if (direction === 2) track.to = from + turn - (turn ? 360 : 0);
      else if (direction === 3) track.to = from + (turn > 180 ? turn - 360 : turn);
    }
  }
}
QObject.install(RotationAnimation);

/** `PropertyAction`: sets its properties at once, to `value` or to the transition's target value. */
export class PropertyAction extends PropertyAnimation {
  static override readonly properties: typeof QObject.properties = { value: { type: "var" }, duration: { type: "int", value: 0 } };

  override begin() {
    super.begin();
    const value = this.property("value")!.peek();
    if (value !== undefined) for (const track of this.tracks) track.to = value;
  }
}
QObject.install(PropertyAction);

/** `ScriptAction`: runs its `script` when the animation reaches it. */
export class ScriptAction extends Animation {
  static override readonly properties: typeof QObject.properties = { script: { type: "var" }, scriptName: { type: "string" } };
  static readonly rowScripts = ["script"];
  static readonly rowParams = "";
  private fired = false;

  length() {
    return 0;
  }

  override begin() {
    this.fired = false;
  }

  seek() {
    const script = this.property("script")!.peek();
    if (this.fired || typeof script !== "function") return;
    this.fired = true;
    script();
  }
}
QObject.install(ScriptAction);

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

  override covers(track: Track) {
    return this.children.some(child => child.covers(track));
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
    const running = animation.property("running")!.peek() && animation.implicit[0]?.property === property;
    if (running && animation.implicit[0].to === value) return;
    if (!running && property.peek() === value) return property.store(value);
    const track = { property, to: value };
    animation.stop();
    if (!animation.covers(track)) property.store(value);
    animation.implicit = [track];
    animation.start();
  }
}
QObject.install(Behavior);
