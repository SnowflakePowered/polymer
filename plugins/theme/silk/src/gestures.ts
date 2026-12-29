import { bindPinch } from "@polymer-fe/frontend/pinch";
import { Transition } from "./motion";

export type ScrollAxis = {
  vertical: boolean;
  position: number;
  limit: number;
  page: number;
  snap: number;
  draw(done: boolean): void;
};

class SwipeVelocity {
  private points: { time: number; x: number; y: number }[] = [];

  add(event: PointerEvent) {
    const last = this.points.at(-1);
    const time = Math.round(event.timeStamp);
    if (last && time - last.time > 40) this.points.length = 0;
    if (last && time <= last.time) {
      last.x = event.clientX;
      last.y = event.clientY;
      return;
    }
    while (this.points.length && (this.points.length >= 20 || time - this.points[0].time > 100)) this.points.shift();
    this.points.push({ time, x: event.clientX, y: event.clientY });
  }

  release(event: PointerEvent, vertical: boolean) {
    const count = this.points.length;
    const last = this.points.at(-1);
    if (!last || count < 3 || event.type !== "pointerup" || event.timeStamp - last.time > 40) return 0;
    let time = 0, square = 0, cube = 0, fourth = 0;
    let distance = 0, linear = 0, quadratic = 0;
    for (const point of this.points) {
      const t = point.time - last.time;
      const d = vertical ? last.y - point.y : last.x - point.x;
      time += t;
      square += t * t;
      cube += t * t * t;
      fourth += t * t * t * t;
      distance += d;
      linear += t * d;
      quadratic += t * t * d;
    }
    const variance = square - time * time / count;
    const covariance = cube - time * square / count;
    const curvature = fourth - square * square / count;
    const slope = linear - time * distance / count;
    const bend = quadratic - square * distance / count;
    const determinant = variance * curvature - covariance * covariance;
    return determinant > 0 ? 1000 * (slope * curvature - bend * covariance) / determinant : 0;
  }
}

export class HomeGestures {
  private releasePinch?: () => void;
  private previous?: PointerEvent;
  private start?: PointerEvent;
  private drag?: ScrollAxis;
  private origin = 0;
  private velocity = new SwipeVelocity();
  private frame = 0;
  private spring = new Transition();
  private consumed = false;
  private blockUntil = 0;
  private scale = window.devicePixelRatio || 1;

  constructor(private root: HTMLElement, zoom: ((delta: number) => void) | undefined,
    private begin: (vertical: boolean) => ScrollAxis | undefined) {
    let lastStep = 1;
    if (zoom) this.releasePinch = bindPinch(root, {
      start: () => {
        this.stop();
        this.consumed = true;
      },
      change(scale) {
        const ratio = scale / lastStep;
        if (ratio < 0.7 || ratio > 1.3) {
          zoom(ratio < 0.7 ? 1 : -1);
          lastStep = scale;
        }
      },
      end: () => {
        lastStep = 1;
        this.blockUntil = performance.now() + 300;
      },
    });
    root.addEventListener("pointerdown", event => this.down(event));
    root.addEventListener("pointermove", event => this.move(event));
    root.addEventListener("pointerup", event => this.release(event));
    root.addEventListener("pointercancel", event => this.release(event));
    root.addEventListener("lostpointercapture", event => this.release(event));
    root.addEventListener("click", event => {
      if (performance.now() < this.blockUntil) {
        event.preventDefault();
        event.stopImmediatePropagation();
      }
      this.blockUntil = 0;
    }, true);
  }

  private down(event: PointerEvent) {
    if (event.pointerType !== "touch" || event.defaultPrevented) return;
    this.blockUntil = 0;
    this.consumed = !!this.drag;
    this.stop();
    if (this.consumed) {
      this.root.setPointerCapture(event.pointerId);
      event.preventDefault();
    }
    if (!(event.target as Element).closest(".dock,.bar,.menu,.back,.moving")) {
      this.start = this.previous = event;
      this.velocity = new SwipeVelocity();
      this.velocity.add(event);
    }
  }

  private move(event: PointerEvent) {
    const previous = this.previous;
    if (!this.start || previous?.pointerId !== event.pointerId) return;
    this.previous = event;
    this.velocity.add(event);
    if (!this.drag) {
      const dx = event.clientX - this.start.clientX, dy = event.clientY - this.start.clientY;
      if (Math.hypot(dx, dy) < 12) return;
      this.root.setPointerCapture(event.pointerId);
      this.consumed = true;
      this.drag = this.begin(Math.abs(dy) > Math.abs(dx));
      if (!this.drag) { this.start = undefined; return; }
      this.origin = this.drag.position;
    }
    event.preventDefault();
    const delta = this.drag.vertical ? previous.clientY - event.clientY : previous.clientX - event.clientX;
    this.drag.position = Math.max(0, Math.min(this.drag.limit, this.drag.position + delta));
    if (!this.frame) this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      this.drag?.draw(false);
    });
  }

  private release(event: PointerEvent) {
    if (event.type === "lostpointercapture" && event.target !== this.root) return;
    if (this.consumed) {
      event.preventDefault();
      this.blockUntil = performance.now() + 300;
    }
    if (event.pointerId !== this.start?.pointerId) return;
    this.start = this.previous = undefined;
    const axis = this.drag;
    if (!axis) return;
    cancelAnimationFrame(this.frame);
    this.frame = 0;
    const velocity = this.velocity.release(event, axis.vertical);
    if (axis.page) {
      const distance = axis.position - this.origin;
      const direction = Math.abs(distance) >= axis.page * 0.12 ? Math.sign(distance)
        : Math.abs(velocity) * this.scale >= 350 ? Math.sign(velocity) : 0;
      return this.snap(axis, (Math.round(this.origin / axis.page) + direction) * axis.page);
    }
    if (Math.abs(velocity) * this.scale < 50) this.finish(axis);
    else this.fling(axis, velocity);
  }

  private fling(axis: ScrollAxis, velocity: number) {
    let last = performance.now();
    const tick = (now: number) => {
      const decay = Math.pow(0.955, Math.max(0, now - last) / 16);
      last = now;
      const delta = velocity * 0.016 * (1 - decay) / 0.045;
      velocity *= decay;
      const position = axis.position + delta;
      axis.position = Math.max(0, Math.min(axis.limit, position));
      if (position !== axis.position || Math.abs(velocity) * this.scale <= 80) return this.finish(axis);
      axis.draw(false);
      this.frame = requestAnimationFrame(tick);
    };
    axis.draw(false);
    this.frame = requestAnimationFrame(tick);
  }

  private finish(axis: ScrollAxis) {
    if (axis.snap) return this.snap(axis, Math.round(axis.position / axis.snap) * axis.snap);
    this.stop();
  }

  private snap(axis: ScrollAxis, target: number) {
    const from = axis.position;
    target = Math.max(0, Math.min(axis.limit, target));
    this.spring.run(Math.abs(target - from) < 0.5 ? 0 : 1500, 1, t => {
      axis.position = from + (target - from) * t;
      if (t === 1) this.stop();
      else axis.draw(false);
    });
  }

  dispose() {
    this.releasePinch?.();
    this.stop(false);
  }

  stop(land = true) {
    cancelAnimationFrame(this.frame);
    this.frame = 0;
    this.spring.stop();
    const axis = this.drag;
    this.start = this.previous = this.drag = undefined;
    if (land) axis?.draw(true);
  }
}
