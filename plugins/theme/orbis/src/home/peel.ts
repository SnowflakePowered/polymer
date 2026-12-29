import { focusTarget } from "../app/platform";
import { createSignal } from "solid-js";
import { Fold, type Point } from "../ui/fold";
import { Glide, brake } from "./motion";

const LEAD = 1.7, DECIDED = 280, AWAY: Point = [1428, 1932];
const PEEL_MS = 650, RETURN_MS = 400, SAMPLE_MS = 100, HOLD_MS = 500;

type Grip = { id: number; x: number; y: number; from: Point; samples: [number, number, number][] };

/** The top right corner of a LiveArea sheet, in Vita pixels to the left of and below where it lies flat. A finger leads it, and letting go turns the sheet over or lets it fall back. */
export class Peel {
  private readonly progress = new Glide(0);
  private readonly span = createSignal<{ from: Point; to: Point } | null>(null);
  private grip: Grip | null = null;
  private endHold?: () => void;

  constructor(private readonly unit: () => number) {}

  readonly corner = (): Point => {
    const span = this.span[0](), progress = this.progress.value();
    if (!span) return Fold.path(progress);
    return [span.from[0] + (span.to[0] - span.from[0]) * progress, span.from[1] + (span.to[1] - span.from[1]) * progress];
  };

  readonly gone = () => this.progress.value() === 1 && this.span[0]()?.to !== Fold.rest;

  hold(index: number, active: () => boolean, tap: () => void, peel: () => void) {
    if (this.grip || this.endHold) return;
    const { input, controllers } = window.Polymer;
    const cancel = () => this.reset();
    const release = (event: Event) => {
      if ((event as CustomEvent<{ index: number }>).detail.index !== index) return;
      const state = input.get(index);
      if (!state || !active()) return cancel();
      if (state.buttons & 2) return;
      cancel();
      tap();
    };
    this.endHold = () => {
      this.endHold = undefined;
      input.removeEventListener("input", release);
      controllers.removeEventListener("playerchange", cancel);
      controllers.removeEventListener("controllerdisconnected", cancel);
      focusTarget.removeEventListener("blur", cancel);
    };
    input.addEventListener("input", release);
    controllers.addEventListener("playerchange", cancel);
    controllers.addEventListener("controllerdisconnected", cancel);
    focusTarget.addEventListener("blur", cancel);
    this.span[1](null);
    this.progress.jump(0);
    this.progress.run(.27, HOLD_MS, () => {
      this.endHold?.();
      if (active() && ((input.get(index)?.buttons ?? 0) & 2)) peel();
      else this.reset();
    }, t => t * t);
  }

  cancelHold() {
    if (this.endHold) this.reset();
  }

  grab(event: PointerEvent) {
    this.cancelHold();
    this.grip = { id: event.pointerId, x: event.clientX, y: event.clientY, from: this.corner(), samples: [] };
  }

  pull(event: PointerEvent) {
    const grip = this.grip;
    if (!grip || event.pointerId !== grip.id) return;
    const x = (grip.x - event.clientX) / this.unit(), y = (event.clientY - grip.y) / this.unit(), now = performance.now();
    if (!grip.samples.length && Math.hypot(x, y) < 8) return;
    grip.samples.push([now, x, y]);
    while (now - grip.samples[0][0] > SAMPLE_MS) grip.samples.shift();
    const from: Point = [Math.max(1, grip.from[0] + x * LEAD), Math.max(1, grip.from[1] + y * LEAD)];
    this.progress.jump(0);
    this.span[1]({ from, to: AWAY });
  }

  /** Lets go of the corner, and tells whether that turns the sheet over. */
  drop(event: PointerEvent) {
    const grip = this.grip;
    if (!grip || event.pointerId !== grip.id) return false;
    if (!grip.samples.length || Math.hypot(event.clientX - grip.x, event.clientY - grip.y) > DECIDED * this.unit()) return true;
    this.release();
    return false;
  }

  release() {
    const span = this.span[0]();
    this.grip = null;
    if (!span) return;
    const pulled = Math.max(0, Math.hypot(span.from[0], span.from[1]) - Math.hypot(...Fold.rest)) / Fold.height;
    this.progress.jump(0);
    this.span[1]({ from: span.from, to: Fold.rest });
    this.progress.run(1, RETURN_MS * (pulled + 1 / 3), () => this.reset(), brake);
  }

  /** Turns the sheet over from where its corner is, carrying on at the speed of the finger. */
  turn(finished: () => void) {
    this.endHold?.();
    if (!this.span[0]()) return this.progress.run(1, PEEL_MS * (1 - this.progress.value()), finished);
    const from = this.corner(), way: Point = [AWAY[0] - from[0], AWAY[1] - from[1]], length = Math.hypot(...way);
    const duration = PEEL_MS * Math.min(1, length / Math.hypot(...AWAY));
    const start = Math.max(0, Math.min(2, this.speed(way) * duration / length));
    this.grip = null;
    this.progress.jump(0);
    this.span[1]({ from, to: AWAY });
    this.progress.run(1, duration, finished, time => time * (start + (1 - start) * time));
  }

  /** How fast the finger was leading the corner along `way` when it let go, in Vita pixels per millisecond. */
  private speed(way: Point) {
    const samples = this.grip?.samples ?? [], [first] = samples, last = samples.at(-1), now = performance.now();
    if (!first || !last || now - first[0] > 2 * SAMPLE_MS) return 0;
    return ((last[1] - first[1]) * way[0] + (last[2] - first[2]) * way[1]) / Math.hypot(...way) / Math.max(16, now - first[0]) * LEAD;
  }

  reset() {
    this.endHold?.();
    this.span[1](null);
    this.progress.jump(0);
  }
}
