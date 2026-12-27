const stiffness: Record<string, number> = { NONE: 0, SNAPPY: 1000, FAST: 600, NORMAL: 200 };

export class FocusMotion {
  private frame = 0;
  private last = 0;
  private position: number[] = [];
  private target: number[] = [];
  private velocity: number[] = [];
  private spring: number;

  constructor(speed: string, private draw: (position: number[]) => void) {
    this.spring = stiffness[speed] ?? stiffness.FAST;
  }

  static phase(now: number, fps = 20) {
    const steps = Math.ceil(1.8 * fps);
    return Math.round(Math.floor(now % 1800 * steps / 1800) * 45 / steps) % 45 / 45;
  }

  static sweep(node: HTMLElement, phase: number) {
    node.style.setProperty("--sweep", phase * 360 + "deg");
  }

  select(target: number[]) {
    if (target.every((v, i) => v === this.target[i])) return;
    this.target = target;
    if (!this.position.length || !this.spring) {
      this.position = target.slice();
      this.velocity = target.map(() => 0);
      this.draw(this.position);
    } else if (!this.frame) {
      this.last = performance.now();
      this.frame = requestAnimationFrame(now => this.tick(now));
    }
  }

  private tick(now: number) {
    const dt = Math.max(0, now - this.last) / 1000;
    this.last = now;
    let moving = false;
    for (let i = 0; i < this.position.length; ++i) {
      const omega = Math.sqrt(i === 3 ? 1500 : this.spring);
      const decay = Math.exp(-omega * dt);
      const offset = this.position[i] - this.target[i];
      const rate = this.velocity[i] + omega * offset;
      const next = (offset + rate * dt) * decay;
      const speed = (this.velocity[i] - omega * rate * dt) * decay;
      const precision = i === 3 ? 0.001 : 0.25;
      const settled = Math.abs(next) < precision && Math.abs(speed) < precision * 60;
      this.position[i] = this.target[i] + (settled ? 0 : next);
      this.velocity[i] = settled ? 0 : speed;
      moving ||= !settled;
    }
    this.draw(this.position);
    this.frame = moving ? requestAnimationFrame(time => this.tick(time)) : 0;
  }

  redraw() {
    if (this.position.length) this.draw(this.position);
  }

  clear() {
    cancelAnimationFrame(this.frame);
    this.frame = 0;
    this.position = [];
    this.target = [];
  }
}
