import { Animator } from "../animation/animation";
import { QmlComponent } from "../engine/builder";
import { Color } from "../engine/color";
import { QObject } from "../engine/object";
import { Item } from "./item";

type Particle = {
  group: string; emitter: Emitter; born: number; life: number; dead: boolean;
  x: number; y: number; vx: number; vy: number; ax: number; ay: number; size: number; endSize: number;
};
type Direction = { sample(): [number, number] };
type Placement = { x: number; y: number; age: number };
type Member = Emitter | ParticlePainter<unknown> | ParticleAffector;

/** QtQuick.Particles `ParticleSystem`: owns the live particles and drives its emitters and painters each frame. */
export class ParticleSystem extends Item {
  static override readonly properties: typeof QObject.properties = { running: { type: "bool", value: true }, paused: { type: "bool" }, empty: { type: "bool", value: true } };
  static override readonly methods: typeof QObject.methods = ["start", "stop", "pause", "resume", "reset"];
  particles: Particle[] = [];
  clock = 0;
  private last = -1;
  private emitters = new Set<Emitter>();
  private painters = new Set<ParticlePainter<unknown>>();
  private affectors = new Set<ParticleAffector>();

  static vary(base: number, variation: number) {
    return base + (Math.random() * 2 - 1) * variation;
  }

  static grouped(groups: string[] | null, particle: Particle) {
    return groups?.length ? groups.includes(particle.group) : particle.group === "";
  }

  static of(item: Item): ParticleSystem | null {
    const explicit = item.property("system")!.get();
    if (explicit instanceof ParticleSystem) return explicit;
    for (let node = item.parent; node; node = node.parent) if (node instanceof ParticleSystem) return node;
    return null;
  }

  register(member: Member, add: boolean) {
    const members: Set<Member> = member instanceof Emitter ? this.emitters : member instanceof ParticleAffector ? this.affectors : this.painters;
    if (add) members.add(member);
    else members.delete(member);
  }

  tick(now: number) {
    const elapsed = this.last < 0 ? 0 : Math.min(100, now - this.last);
    this.last = now;
    this.clock += elapsed;
    for (const emitter of this.emitters) emitter.emit(this, elapsed);
    this.particles = this.particles.filter(particle => {
      particle.dead = this.clock - particle.born >= particle.life;
      if (particle.dead) particle.emitter.alive--;
      return !particle.dead;
    });
    const seconds = elapsed / 1000;
    for (const particle of this.particles) {
      particle.vx += particle.ax * seconds;
      particle.vy += particle.ay * seconds;
      particle.x += particle.vx * seconds;
      particle.y += particle.vy * seconds;
    }
    for (const affector of this.affectors) affector.apply(this, seconds);
    for (const painter of this.painters) painter.render(this);
    this.property("empty")!.store(!this.particles.length);
  }

  start() {
    this.property("running")!.set(true);
  }

  stop() {
    this.property("running")!.set(false);
  }

  pause() {
    this.property("paused")!.set(true);
  }

  resume() {
    this.property("paused")!.set(false);
  }

  reset() {
    for (const particle of this.particles) Object.assign(particle, { dead: true }).emitter.alive--;
    for (const painter of this.painters) painter.render(this);
    this.particles = [];
  }

  private schedule() {
    this.last = -1;
    if (this.completed && this.read<boolean>("running") && !this.read<boolean>("paused")) Animator.add(this);
    else Animator.remove(this);
    if (!this.read<boolean>("running")) this.reset();
  }

  override changed(name: string) {
    super.changed(name);
    if (name === "running" || name === "paused") this.schedule();
  }

  override componentComplete() {
    super.componentComplete();
    this.schedule();
  }

  override destroy() {
    Animator.remove(this);
    super.destroy();
  }
}
QObject.install(ParticleSystem);

/** Shared base of emitters, painters and affectors: joins its `system`, or the nearest enclosing one, once complete. */
export abstract class ParticleMember extends Item {
  static override readonly properties: typeof QObject.properties = { system: { type: "var", value: null } };
  protected particleSystem: ParticleSystem | null = null;

  override componentComplete() {
    super.componentComplete();
    this.particleSystem = ParticleSystem.of(this);
    this.particleSystem?.register(this as unknown as Member, true);
  }

  override destroy() {
    this.particleSystem?.register(this as unknown as Member, false);
    super.destroy();
  }
}

/** QtQuick.Particles `Emitter`: spawns particles over its area at `emitRate` per second. */
export class Emitter extends ParticleMember {
  static override readonly properties: typeof QObject.properties = {
    group: { type: "string" }, emitRate: { type: "real", value: 10 }, lifeSpan: { type: "int", value: 1000 },
    lifeSpanVariation: { type: "int" }, maximumEmitted: { type: "int", value: -1 }, startTime: { type: "int" }, size: { type: "real", value: 16 },
    endSize: { type: "real", value: -1 }, sizeVariation: { type: "real" }, velocity: { type: "var", value: null }, acceleration: { type: "var", value: null },
  };
  static override readonly methods: typeof QObject.methods = ["burst", "pulse"];
  alive = 0;
  private carry = 0;
  private pulsing = 0;
  private started = false;

  emit(system: ParticleSystem, elapsed: number) {
    const rate = this.read<number>("emitRate");
    if (!this.started) {
      this.started = true;
      const prefill = Math.floor(rate * this.read<number>("startTime") / 1000);
      for (let index = 0; index < prefill; index++) this.spawn(system, { x: Math.random() * this.width, y: Math.random() * this.height, age: index * 1000 / rate });
    }
    if (!this.enabled && this.pulsing <= 0) return void (this.carry = 0);
    this.pulsing -= elapsed;
    for (this.carry += rate * elapsed / 1000; this.carry >= 1; this.carry--) this.spawn(system, { x: Math.random() * this.width, y: Math.random() * this.height, age: 0 });
  }

  burst(count: number, x?: number, y?: number) {
    if (!this.particleSystem) return;
    for (let index = 0; index < count; index++) this.spawn(this.particleSystem, { x: x ?? Math.random() * this.width, y: y ?? Math.random() * this.height, age: 0 });
  }

  pulse(duration: number) {
    this.pulsing = duration;
  }

  private spawn(system: ParticleSystem, placement: Placement) {
    const maximum = this.read<number>("maximumEmitted"), life = ParticleSystem.vary(this.read<number>("lifeSpan"), this.read<number>("lifeSpanVariation"));
    if (maximum >= 0 && this.alive >= maximum || placement.age >= life) return;
    const variation = ParticleSystem.vary(0, this.read<number>("sizeVariation")), size = this.read<number>("size"), endSize = this.read<number>("endSize");
    const point = this.mapToItem(system, placement.x, placement.y), age = placement.age / 1000;
    const [vx, vy] = (this.read<Direction | null>("velocity"))?.sample() ?? [0, 0], [ax, ay] = (this.read<Direction | null>("acceleration"))?.sample() ?? [0, 0];
    system.particles.push({
      group: this.read<string>("group"), emitter: this, born: system.clock - placement.age, life, dead: false,
      x: point.x + vx * age + ax * age * age / 2, y: point.y + vy * age + ay * age * age / 2, vx: vx + ax * age, vy: vy + ay * age, ax, ay,
      size: Math.max(0, size + variation), endSize: Math.max(0, (endSize < 0 ? size : endSize) + variation),
    });
    this.alive++;
  }
}
QObject.install(Emitter);

/** QtQuick.Particles `AngleDirection`: a velocity at an angle in degrees, clockwise from the positive x axis. */
export class AngleDirection extends QObject {
  static override readonly properties: typeof QObject.properties = {
    angle: { type: "real" }, angleVariation: { type: "real" }, magnitude: { type: "real" }, magnitudeVariation: { type: "real" },
  };

  sample(): [number, number] {
    const angle = ParticleSystem.vary(this.property("angle")!.get() as number, this.property("angleVariation")!.get() as number) * Math.PI / 180;
    const magnitude = ParticleSystem.vary(this.property("magnitude")!.get() as number, this.property("magnitudeVariation")!.get() as number);
    return [Math.cos(angle) * magnitude, Math.sin(angle) * magnitude];
  }
}
QObject.install(AngleDirection);

/** QtQuick.Particles `PointDirection`: a velocity given as x and y components. */
export class PointDirection extends QObject {
  static override readonly properties: typeof QObject.properties = { x: { type: "real" }, y: { type: "real" }, xVariation: { type: "real" }, yVariation: { type: "real" } };

  sample(): [number, number] {
    return [
      ParticleSystem.vary(this.property("x")!.get() as number, this.property("xVariation")!.get() as number),
      ParticleSystem.vary(this.property("y")!.get() as number, this.property("yVariation")!.get() as number),
    ];
  }
}
QObject.install(PointDirection);

/** Shared base of particle painters: one view per live particle of its `groups`, placed in painter coordinates. */
export abstract class ParticlePainter<View> extends ParticleMember {
  static override readonly properties: typeof QObject.properties = { groups: { type: "var", value: [] } };
  protected views = new Map<Particle, View>();

  render(system: ParticleSystem) {
    for (const [particle, view] of this.views) {
      if (!particle.dead) continue;
      this.release(view);
      this.views.delete(particle);
    }
    const groups = this.read<string[] | null>("groups"), offset = system.mapToItem(this, 0, 0);
    for (const particle of system.particles) {
      if (!ParticleSystem.grouped(groups, particle)) continue;
      const progress = (system.clock - particle.born) / particle.life, x = offset.x + particle.x, y = offset.y + particle.y;
      let view = this.views.get(particle);
      if (view === undefined) this.views.set(particle, view = this.acquire(particle));
      this.update(view, particle, x, y, progress);
    }
  }

  protected abstract acquire(particle: Particle): View;
  protected abstract update(view: View, particle: Particle, x: number, y: number, progress: number): void;
  protected abstract release(view: View): void;

  override destroy() {
    for (const view of this.views.values()) this.release(view);
    this.views.clear();
    super.destroy();
  }
}

type Sprite = { node: HTMLElement; base: number; alpha: number; transform: string; opacity: string };

/** QtQuick.Particles `ImageParticle`: draws each particle as its `source` image, sized from `size` to `endSize`. */
export class ImageParticle extends ParticlePainter<Sprite> {
  static override readonly properties: typeof QObject.properties = {
    source: { type: "url" }, alpha: { type: "real", value: 1 }, alphaVariation: { type: "real" }, entryEffect: { type: "int", value: 1 },
    color: { type: "color", value: "" }, colorVariation: { type: "real" },
  };
  static override readonly enums: typeof QObject.enums = { None: 0, Fade: 1, Scale: 2 };

  protected acquire(particle: Particle): Sprite {
    const node = document.createElement("div"), base = Math.max(1, particle.size, particle.endSize);
    const color = this.read<string>("color"), variation = this.read<number>("colorVariation"), image = `url("${this.read<string>("source")}")`;
    const [r, g, b, a] = Color.parse(color), tint = (channel: number) => ParticleSystem.vary(channel / 255, variation);
    Object.assign(node.style, {
      position: "absolute", left: `${-base / 2}px`, top: `${-base / 2}px`, width: `${base}px`, height: `${base}px`, pointerEvents: "none",
      ...color ? { backgroundColor: Color.rgba(tint(r), tint(g), tint(b), ParticleSystem.vary(a, variation)), maskImage: image, maskSize: "100% 100%" } : { backgroundImage: image, backgroundSize: "100% 100%" },
    });
    this.node.appendChild(node);
    return { node, base, alpha: ParticleSystem.vary(0, this.read<number>("alphaVariation")), transform: "", opacity: "" };
  }

  protected update(sprite: Sprite, particle: Particle, x: number, y: number, progress: number) {
    const effect = this.read<number>("entryEffect"), fade = Math.min(progress * 10, 1) * (1 - Math.min(Math.max((progress - 0.75) * 4, 0), 1));
    const scale = (particle.size + (particle.endSize - particle.size) * progress) / sprite.base * (effect === 2 ? fade : 1);
    const transform = `translate(${x.toFixed(1)}px, ${y.toFixed(1)}px) scale(${scale.toFixed(2)})`;
    const opacity = (Math.min(1, Math.max(0, this.read<number>("alpha") + sprite.alpha)) * (effect === 1 ? fade : 1)).toFixed(2);
    if (transform !== sprite.transform) sprite.node.style.transform = sprite.transform = transform;
    if (opacity !== sprite.opacity) sprite.node.style.opacity = sprite.opacity = opacity;
  }

  protected release(sprite: Sprite) {
    sprite.node.remove();
  }
}
QObject.install(ImageParticle);

/** QtQuick.Particles `ItemParticle`: creates one `delegate` item per particle, centred on it. */
export class ItemParticle extends ParticlePainter<Item | null> {
  static override readonly properties: typeof QObject.properties = { delegate: { type: "Component", value: null }, fade: { type: "bool", value: true } };
  static readonly defaultComponent = "delegate";

  protected acquire(): Item | null {
    const delegate = this.read<QmlComponent | null>("delegate"), item = delegate instanceof QmlComponent ? delegate.create(this) : null;
    return item instanceof Item ? item : null;
  }

  protected update(item: Item | null, _particle: Particle, x: number, y: number, progress: number) {
    if (!item) return;
    item.x = x - item.width / 2;
    item.y = y - item.height / 2;
    if (this.read<boolean>("fade")) item.property("opacity")!.set(progress < 0.1 ? progress * 10 : progress > 0.9 ? (1 - progress) * 10 : 1);
  }

  protected release(item: Item | null) {
    item?.destroy();
  }
}
QObject.install(ItemParticle);

/** Shared base of affectors: adjusts the live particles of its `groups` that lie inside its area, or all of them when it has no size. */
export abstract class ParticleAffector extends ParticleMember {
  static override readonly properties: typeof QObject.properties = { groups: { type: "var", value: [] } };

  apply(system: ParticleSystem, seconds: number) {
    if (!this.enabled) return;
    const groups = this.read<string[] | null>("groups"), origin = this.mapToItem(system, 0, 0), bounded = this.width > 0 && this.height > 0;
    for (const particle of system.particles) {
      const inside = !bounded || particle.x >= origin.x && particle.y >= origin.y && particle.x < origin.x + this.width && particle.y < origin.y + this.height;
      if (inside && ParticleSystem.grouped(groups, particle)) this.affect(particle, seconds);
    }
  }

  protected abstract affect(particle: Particle, seconds: number): void;
}

type Drift = { speed: [number, number]; push: [number, number]; peak: [number, number] };

/** QtQuick.Particles `Wander`: drifts particles back and forth with a randomly reversing push of `pace` per second. */
export class Wander extends ParticleAffector {
  static override readonly properties: typeof QObject.properties = {
    xVariance: { type: "real" }, yVariance: { type: "real" }, pace: { type: "real" }, affectedParameter: { type: "int" },
  };
  static override readonly enums: typeof QObject.enums = { Position: 0, Velocity: 1, Acceleration: 2 };
  private drifts = new WeakMap<Particle, Drift>();

  protected affect(particle: Particle, seconds: number) {
    const variance = [this.read<number>("xVariance"), this.read<number>("yVariance")], pace = this.read<number>("pace");
    let drift = this.drifts.get(particle);
    if (!drift) this.drifts.set(particle, drift = { speed: [0, 0], push: [ParticleSystem.vary(0, pace), ParticleSystem.vary(0, pace)], peak: [variance[0], variance[1]] });
    for (const axis of [0, 1]) {
      if (!variance[axis]) continue;
      if (drift.speed[axis] > drift.peak[axis] && drift.push[axis] > 0 || drift.speed[axis] < -drift.peak[axis] && drift.push[axis] < 0) {
        drift.push[axis] = -drift.push[axis];
        drift.peak[axis] = variance[axis] * (1 + Math.random());
      }
      drift.speed[axis] += drift.push[axis] * seconds;
    }
    const [dx, dy] = [drift.speed[0] * seconds, drift.speed[1] * seconds], parameter = this.read<number>("affectedParameter");
    const [x, y]: [keyof Particle, keyof Particle] = parameter === 2 ? ["ax", "ay"] : parameter === 1 ? ["vx", "vy"] : ["x", "y"];
    (particle[x] as number) += dx;
    (particle[y] as number) += dy;
  }
}
QObject.install(Wander);
