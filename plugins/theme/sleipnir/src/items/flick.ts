import { Animator } from "../animation/animation";
import type { Item } from "./item";

type FlickPhase = "idle" | "drag" | "flick";

export interface FlickHost extends Item {
  flickEnabled(): boolean;
  flickAxes(): readonly [boolean, boolean];
  flickPosition(): readonly [number, number];
  flickLimit(): readonly [number, number];
  flickDecay(): number;
  flickMaximum(): number;
  flickTo(x: number, y: number): void;
  flickRelease?(velocityX: number, velocityY: number, origin: readonly [number, number]): boolean;
}

type Press = { id: number; x: number; y: number; origin: readonly [number, number]; target: EventTarget | null };

const THRESHOLD = 8;
const SAMPLE_WINDOW = 100;

/** Drag-to-scroll with momentum for Flickable and the item views, claiming the pointer from child MouseAreas once a drag starts. */
export class Flick {
  private static owners = new Map<number, Flick>();
  private press: Press | null = null;
  private dragging = false;
  private suppress = false;
  private canceling = false;
  private samples: [number, number, number][] = [];
  private velocity: [number, number] = [0, 0];
  private last = 0;
  private current: FlickPhase = "idle";

  constructor(private host: FlickHost) {
    const node = host.node;
    node.addEventListener("pointerdown", event => this.down(event as PointerEvent), true);
    node.addEventListener("pointermove", event => this.move(event as PointerEvent), true);
    node.addEventListener("pointerup", event => this.up(event as PointerEvent), true);
    node.addEventListener("pointercancel", () => this.canceled(), true);
    node.addEventListener("click", event => {
      if (!this.suppress) return;
      this.suppress = false;
      event.stopPropagation();
      event.preventDefault();
    }, true);
  }

  get active() {
    return this.dragging || this.velocity[0] !== 0 || this.velocity[1] !== 0;
  }

  private down(event: PointerEvent) {
    this.suppress = false;
    if (event.button !== 0 || !this.host.flickEnabled()) return;
    const flinging = this.velocity[0] !== 0 || this.velocity[1] !== 0;
    this.stop();
    if (flinging) this.phase("idle");
    this.press = { id: event.pointerId, x: event.clientX, y: event.clientY, origin: this.host.flickPosition(), target: event.target };
    this.samples = [[event.timeStamp, event.clientX, event.clientY]];
  }

  private move(event: PointerEvent) {
    const press = this.press, owner = Flick.owners.get(event.pointerId);
    if (!press || event.pointerId !== press.id || owner && owner !== this) return;
    const dx = event.clientX - press.x, dy = event.clientY - press.y;
    if (!this.dragging && !this.claim(press, dx, dy)) return;
    event.stopPropagation();
    const [horizontal, vertical] = this.host.flickAxes(), [maxX, maxY] = this.host.flickLimit();
    this.host.flickTo(
      horizontal ? Math.max(0, Math.min(maxX, press.origin[0] - dx)) : press.origin[0],
      vertical ? Math.max(0, Math.min(maxY, press.origin[1] - dy)) : press.origin[1],
    );
    this.samples.push([event.timeStamp, event.clientX, event.clientY]);
    while (this.samples.length > 2 && event.timeStamp - this.samples[0][0] > SAMPLE_WINDOW) this.samples.shift();
    const [start, x, y] = this.samples[0], elapsed = (event.timeStamp - start) / 1000;
    if (elapsed > 0) this.publishVelocity(horizontal ? (x - event.clientX) / elapsed : 0, vertical ? (y - event.clientY) / elapsed : 0);
  }

  private claim(press: Press, dx: number, dy: number) {
    const [horizontal, vertical] = this.host.flickAxes(), [maxX, maxY] = this.host.flickLimit();
    const x = Math.abs(dx), y = Math.abs(dy);
    const wanted = horizontal && vertical ? Math.hypot(dx, dy) > THRESHOLD && (maxX > 0 || maxY > 0)
      : horizontal ? x > THRESHOLD && x > y && maxX > 0
      : vertical && y > THRESHOLD && y > x && maxY > 0;
    if (!wanted || Flick.owners.has(press.id)) return false;
    Flick.owners.set(press.id, this);
    this.dragging = true;
    this.host.node.setPointerCapture(press.id);
    this.canceling = true;
    press.target?.dispatchEvent(new PointerEvent("pointercancel", { bubbles: true, pointerId: press.id }));
    this.canceling = false;
    this.phase("drag");
    return true;
  }

  private up(event: PointerEvent) {
    const press = this.press;
    if (!press || event.pointerId !== press.id) return;
    this.press = null;
    if (!this.dragging) return;
    event.stopPropagation();
    this.dragging = false;
    this.suppress = true;
    Flick.owners.delete(press.id);
    this.release(press.origin);
  }

  private canceled() {
    if (this.canceling || !this.press) return;
    if (this.dragging) Flick.owners.delete(this.press.id);
    const dragged = this.dragging;
    this.press = null;
    this.dragging = false;
    if (dragged) this.phase("idle");
  }

  private release(origin: readonly [number, number]) {
    const first = this.samples[0], last = this.samples[this.samples.length - 1], elapsed = (last[0] - first[0]) / 1000;
    const [horizontal, vertical] = this.host.flickAxes(), maximum = this.host.flickMaximum();
    const speed = (delta: number, enabled: boolean) => enabled && elapsed > 0 ? Math.max(-maximum, Math.min(maximum, -delta / elapsed)) : 0;
    const velocityX = speed(last[1] - first[1], horizontal), velocityY = speed(last[2] - first[2], vertical);
    if (this.host.flickRelease?.(velocityX, velocityY, origin)) return this.phase("idle");
    if (Math.hypot(velocityX, velocityY) < 50) return this.phase("idle");
    this.velocity = [velocityX, velocityY];
    this.publishVelocity(velocityX, velocityY);
    this.last = performance.now();
    this.phase("flick");
    Animator.add(this);
  }

  tick(now: number) {
    const elapsed = Math.min(0.05, (now - this.last) / 1000), deceleration = this.host.flickDecay();
    this.last = now;
    const [x, y] = this.host.flickPosition(), [maxX, maxY] = this.host.flickLimit();
    const step = (position: number, velocity: number, limit: number): [number, number] => {
      const next = Math.sign(velocity) * Math.max(0, Math.abs(velocity) - deceleration * elapsed);
      const moved = position + (velocity + next) / 2 * elapsed, clamped = Math.max(0, Math.min(limit, moved));
      return [clamped, clamped === moved ? next : 0];
    };
    const [nextX, velocityX] = step(x, this.velocity[0], maxX), [nextY, velocityY] = step(y, this.velocity[1], maxY);
    this.velocity = [velocityX, velocityY];
    this.publishVelocity(velocityX, velocityY);
    this.host.flickTo(nextX, nextY);
    if (velocityX || velocityY) return;
    Animator.remove(this);
    this.phase("idle");
  }

  private publishVelocity(x: number, y: number) {
    const max = this.host.flickMaximum();
    this.host.property("horizontalVelocity")?.store(Math.max(-max, Math.min(max, x)));
    this.host.property("verticalVelocity")?.store(Math.max(-max, Math.min(max, y)));
  }

  private phase(next: FlickPhase) {
    const previous = this.current, host = this.host;
    if (previous === next) return;
    this.current = next;
    if (next === "idle") this.publishVelocity(0, 0);
    const set = (name: string, value: boolean) => host.property(name)?.store(value);
    const emit = (name: string) => host.signal(name)?.emit();
    set("dragging", next === "drag");
    set("flicking", next === "flick");
    set("moving", next !== "idle");
    if (previous === "idle") emit("movementStarted");
    if (next === "drag") emit("dragStarted");
    if (previous === "drag") emit("dragEnded");
    if (next === "flick") emit("flickStarted");
    if (previous === "flick") emit("flickEnded");
    if (next === "idle") emit("movementEnded");
  }

  cancel() {
    this.stop();
    this.phase("idle");
  }

  stop() {
    Animator.remove(this);
    this.velocity = [0, 0];
  }
}
