type Press = { id: number; x: number; y: number; origin: number; target: EventTarget | null };

const SLOP = 11;
const FRICTION = 4;
const END_FRICTION = 20;
const DECELERATION = 20;
const STILL = 12;
const END_STILL = 120;
const BOUNCE_MS = 200;
const SAMPLE_MS = 100;
const STRETCH_LENGTH = 960;
const STRETCH_REST = 1 / 15;

/** Finger scrolling with the Vita's own friction, in Vita pixels, for the list inside `view`. A list which can `give` is pulled past its ends, where its rows spread apart from the end they are pulled from, and bounces back. */
export class TouchScroll {
  private press: Press | null = null;
  private dragging = false;
  private canceling = false;
  private suppress = false;
  private samples: [number, number][] = [];
  private velocity = 0;
  private bounce: { from: number; started: number; duration: number } | null = null;
  private over = 0;
  private stretched: { row: HTMLElement; above: number; below: number }[] = [];
  private frame = 0;
  private last = 0;

  constructor(private readonly view: HTMLElement, private readonly unit: () => number, private readonly find = () => view.firstElementChild as HTMLElement, private readonly give = true) {
    view.addEventListener("pointerdown", event => this.down(event), true);
    view.addEventListener("pointermove", event => this.move(event), true);
    view.addEventListener("pointerup", event => this.up(event), true);
    view.addEventListener("pointercancel", () => { if (!this.canceling) this.release(); }, true);
    view.addEventListener("wheel", () => this.halt(), true);
    view.addEventListener("focusin", () => { if (!this.press) this.halt(); });
    view.addEventListener("click", event => {
      if (!this.suppress) return;
      this.suppress = false;
      event.stopPropagation();
      event.preventDefault();
    }, true);
  }

  halt() {
    this.stop();
    this.over = 0;
    this.spread();
  }

  private get list() { return this.find(); }

  private limit() { return Math.max(0, this.list.scrollHeight - this.list.clientHeight) / this.unit(); }

  private position() { return this.list.scrollTop / this.unit() + this.over; }

  private place(position: number) {
    const inside = Math.max(0, Math.min(this.limit(), position));
    this.over = this.give ? position - inside : 0;
    if (!this.give && position !== inside) this.velocity = 0;
    this.list.scrollTop = inside * this.unit();
    this.spread();
  }

  private spread() {
    if (!this.over) {
      for (const { row } of this.stretched) row.style.transform = "";
      this.stretched = [];
      return;
    }
    if (!this.stretched.length) this.stretched = this.measure();
    const stretch = Math.sqrt(Math.abs(this.over) / STRETCH_LENGTH + STRETCH_REST) - Math.sqrt(STRETCH_REST);
    for (const { row, above, below } of this.stretched) row.style.transform = `translateY(${((this.over < 0 ? above : -below) * stretch).toFixed(2)}px)`;
  }

  private measure() {
    const view = this.view.getBoundingClientRect();
    const rows = [...this.list.children].map(row => ({ row: row as HTMLElement, box: row.getBoundingClientRect() }));
    const top = rows[0]?.box.top ?? 0, bottom = rows.at(-1)?.box.bottom ?? 0;
    return rows.filter(({ box }) => box.bottom > view.top && box.top < view.bottom).map(({ row, box }) => ({ row, above: box.top - top, below: bottom - box.bottom }));
  }

  private stop() {
    cancelAnimationFrame(this.frame);
    this.frame = 0;
    this.velocity = 0;
    this.bounce = null;
  }

  private down(event: PointerEvent) {
    this.suppress = false;
    if (event.button !== 0 || (event.target as Element).closest(".ob-slider")) return;
    this.suppress = this.frame !== 0;
    this.stop();
    this.press = { id: event.pointerId, x: event.clientX, y: event.clientY, origin: this.position(), target: event.target };
    this.samples = [[performance.now(), event.clientY]];
  }

  private move(event: PointerEvent) {
    const press = this.press;
    if (!press || event.pointerId !== press.id) return;
    const travel = event.clientY - press.y;
    if (!this.dragging && !this.claim(press, Math.abs(event.clientX - press.x), Math.abs(travel))) return;
    event.stopPropagation();
    this.place(press.origin - travel / this.unit());
    this.samples.push([performance.now(), event.clientY]);
    this.recent();
  }

  private claim(press: Press, x: number, y: number) {
    if (y < SLOP * this.unit() || y < x || !this.give && !this.limit()) return false;
    this.dragging = true;
    this.view.setPointerCapture(press.id);
    this.canceling = true;
    press.target?.dispatchEvent(new PointerEvent("pointercancel", { bubbles: true, pointerId: press.id }));
    this.canceling = false;
    return true;
  }

  private recent() {
    const now = performance.now();
    while (this.samples.length && now - this.samples[0][0] > SAMPLE_MS) this.samples.shift();
  }

  private up(event: PointerEvent) {
    if (event.pointerId !== this.press?.id) return;
    if (this.dragging) event.stopPropagation();
    this.suppress ||= this.dragging;
    this.release();
  }

  private release() {
    if (!this.press) return;
    if (this.dragging) {
      this.recent();
      const first = this.samples[0], last = this.samples.at(-1);
      if (first && last && last[0] > first[0]) this.velocity = (first[1] - last[1]) / this.unit() / (last[0] - first[0]) * 1000;
    }
    this.press = null;
    this.dragging = false;
    if (!this.velocity && !this.over) return;
    this.last = performance.now();
    this.frame = requestAnimationFrame(this.tick);
  }

  private readonly tick = (now: number) => {
    const delta = Math.min(0.05, Math.max(0, (now - this.last) / 1000));
    this.last = now;
    if (this.velocity) this.glide(delta);
    else this.settle(now);
    this.frame = this.velocity || this.over ? requestAnimationFrame(this.tick) : 0;
  };

  private glide(delta: number) {
    const speed = Math.abs(this.velocity), outside = this.over !== 0;
    const next = speed - Math.min(speed, (speed * (outside ? END_FRICTION : FRICTION) + DECELERATION) * delta);
    this.velocity = next < (outside ? END_STILL : STILL) ? 0 : Math.sign(this.velocity) * next;
    this.place(this.position() + this.velocity * delta);
  }

  private settle(now: number) {
    this.bounce ??= { from: this.over, started: now, duration: BOUNCE_MS * Math.max(1, Math.abs(this.over)) ** 0.25 };
    const { from, started, duration } = this.bounce;
    const left = 1 - Math.min(1, (now - started) / duration), edge = from < 0 ? 0 : this.limit();
    this.place(edge + from * left ** 3);
    if (!left) this.bounce = null;
  }
}
