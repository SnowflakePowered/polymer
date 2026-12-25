import { createSignal, onCleanup } from "solid-js";
import { CANVAS, type HomeControl } from "./control";
import { SLOTS } from "./layout";

const TENSION = 256, DRAG = 3.6, LEAD = 0.045, REACH = 14000;

type Float = { x: number; y: number; dx: number; dy: number };

/** Floats bubbles about their slots: each wanders on its own slow path, and swings past its label when the screen moves. */
export class Drift {
  private readonly floats: Float[] = Array.from({ length: SLOTS }, () => ({ x: 0, y: 0, dx: 0, dy: 0 }));
  private readonly turns = Array.from({ length: SLOTS }, () => createSignal(0));
  private readonly elements = new Map<HTMLElement, () => number>();
  private frame = 0;
  private last = 0;
  private place = [0, 0];
  private speed = [0, 0];

  constructor(private readonly home: HomeControl) {}

  readonly turn = (slot: number) => this.turns[slot][0]();

  attach(element: HTMLElement, slot: () => number) {
    this.elements.set(element, slot);
    onCleanup(() => this.elements.delete(element));
    if (this.frame) return;
    this.last = performance.now();
    this.place = this.screen();
    this.speed = [0, 0];
    this.frame = requestAnimationFrame(this.tick);
  }

  private screen() { return [-this.home.camera.value() * CANVAS.width, -this.home.scroll.value() * CANVAS.height]; }

  private readonly tick = (now: number) => {
    this.frame = 0;
    if (!this.elements.size) return;
    this.frame = requestAnimationFrame(this.tick);
    const delta = Math.min(0.04, (now - this.last) / 1000);
    this.last = now;
    if (delta <= 0) return;
    const place = this.screen();
    const speed = place.map((value, axis) => Math.max(-REACH, Math.min(REACH, (value - this.place[axis]) / delta)));
    const push = speed.map((value, axis) => (value - this.speed[axis]) * LEAD);
    this.place = place;
    this.speed = speed;
    const poses = this.floats.map((float, slot) => this.pose(float, slot, push, delta, now / 1000));
    for (const [element, slot] of this.elements) element.style.transform = poses[slot()];
  };

  private pose(float: Float, slot: number, push: number[], delta: number, time: number) {
    const tension = TENSION * (0.88 + 0.24 * ((slot * 0.618) % 1));
    float.dx += push[0] - (tension * float.x + DRAG * float.dx) * delta;
    float.dy += push[1] - (tension * float.y + DRAG * float.dy) * delta;
    float.x += float.dx * delta;
    float.y += float.dy * delta;
    const loose = 1 - this.home.zoom.value(), reach = loose * (0.7 + 0.6 * ((slot * 0.382) % 1));
    const x = float.x + reach * (5 * Math.sin(time * 0.71 + slot * 2.4) + 3 * Math.sin(time * 0.43 + slot * 4.1));
    const y = float.y + reach * (3.6 * Math.sin(time * 0.63 + slot * 1.7) + 2 * Math.sin(time * 0.97 + slot * 3.3));
    this.turns[slot][1](Math.round(x * 1.4));
    return `translate(${(x / 16).toFixed(3)}rem, ${(y / 16).toFixed(3)}rem) rotate(${(x * 0.45).toFixed(2)}deg)`;
  }
}
