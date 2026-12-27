import { createSignal, untrack, type Accessor } from "solid-js";

const REST = 0.0008;

/** A value that eases towards its target on a shared frame loop. */
export class Glide {
  private static active = new Set<Glide>();
  private static frame = 0;
  private static last = 0;
  readonly value: Accessor<number>;
  private readonly write: (value: number) => void;
  private target: number;
  private duration = 0;
  private curve = (progress: number) => progress;
  private from = 0;
  private started = 0;
  private finished: (() => void) | undefined;

  constructor(initial: number, private readonly rate = 11) {
    const [value, write] = createSignal(initial);
    this.value = value;
    this.write = next => write(next);
    this.target = initial;
  }

  get goal() { return this.target; }

  to(target: number, finished?: () => void) {
    this.target = target;
    this.duration = 0;
    this.begin(finished);
  }

  /** Runs to `target` over `duration` milliseconds, at a constant speed unless `curve` bends it. */
  run(target: number, duration: number, finished?: () => void, curve = (progress: number) => progress) {
    this.curve = curve;
    this.target = target;
    this.duration = duration;
    this.from = untrack(this.value);
    this.started = performance.now();
    this.begin(finished);
  }

  jump(value: number) {
    this.target = value;
    this.finished = undefined;
    Glide.active.delete(this);
    this.write(value);
  }

  stop() { Glide.active.delete(this); }

  private begin(finished?: () => void) {
    this.finished = finished;
    if (!Glide.frame) {
      Glide.last = performance.now();
      Glide.frame = requestAnimationFrame(Glide.tick);
    }
    Glide.active.add(this);
  }

  private step(now: number, delta: number) {
    const progress = this.duration ? Math.min(1, (now - this.started) / this.duration) : 0;
    const next = this.duration ? this.from + (this.target - this.from) * this.curve(progress)
      : this.value() + (this.target - this.value()) * (1 - Math.exp(-delta * this.rate));
    if (this.duration ? progress < 1 : Math.abs(this.target - next) > REST) return this.write(next);
    this.write(this.target);
    Glide.active.delete(this);
    const finished = this.finished;
    this.finished = undefined;
    finished?.();
  }

  private static readonly tick = (now: number) => {
    const delta = Math.min(0.05, Math.max(0, (now - Glide.last) / 1000));
    Glide.last = now;
    Glide.frame = 0;
    for (const glide of [...Glide.active]) glide.step(now, delta);
    if (Glide.active.size && !Glide.frame) Glide.frame = requestAnimationFrame(Glide.tick);
  };
}

export const brake = (t: number) => t * (2 - t);
export const ease = (t: number) => t * t * (3 - 2 * t);
export const span = (progress: number, start: number, end: number) => ease(Math.max(0, Math.min(1, (progress - start) / (end - start))));
