import type { Home } from "./home";

export const stiffness: Record<string, number> = { NONE: 0, SNAPPY: 1000, FAST: 600, NORMAL: 200 };

export class Transition {
  private frame = 0;

  stop() {
    cancelAnimationFrame(this.frame);
    this.frame = 0;
  }

  static spring(force: number, damping: number) {
    const rate = Math.sqrt(force) * damping;
    const frequency = Math.sqrt(force * (1 - damping * damping));
    return (elapsed: number) => {
      const time = Math.max(0, elapsed) / 1000;
      const decay = Math.exp(-time * rate);
      const wave = frequency ? Math.cos(time * frequency) + rate / frequency * Math.sin(time * frequency) : 1 + rate * time;
      return decay < 0.0005 ? 1 : 1 - decay * wave;
    };
  }

  run(force: number, damping: number, draw: (progress: number, elapsed: number) => void) {
    this.stop();
    if (!force) return draw(1, Infinity);
    const start = performance.now();
    const progress = Transition.spring(force, damping);
    const tick = (now: number) => {
      const elapsed = Math.max(0, now - start);
      const value = progress(elapsed);
      if (value === 1) return draw(1, Infinity);
      this.frame = requestAnimationFrame(tick);
      draw(value, elapsed);
    };
    tick(start);
  }
}

export class FocusMotion {
  private pending?: () => void;
  private frame = 0;
  private last = 0;
  private position: number[] = [];
  private target: number[] = [];
  private velocity: number[] = [];
  private spring: number;

  constructor(speed: string, private draw: (position: number[]) => void) {
    this.spring = stiffness[speed] ?? stiffness.FAST;
  }

  static smoothstep(t: number) {
    const x = Math.min(1, Math.max(0, t));
    return x * x * (3 - 2 * x);
  }

  static standard(x: number) {
    if (x <= 0 || x >= 1) return x <= 0 ? 0 : 1;
    let t = x;
    for (let i = 0; i < 5; i++) {
      t -= (t * (1.2 + t * (1.6 * t - 1.8)) - x) / (1.2 + t * (4.8 * t - 3.6));
    }
    return this.smoothstep(t);
  }

  static phase(now: number) {
    return now % 1800 / 1800;
  }

  static sweep(node: HTMLElement, phase: number) {
    node.style.setProperty("--sweep", phase * 360 + "deg");
  }

  select(target: number[]) {
    if (target.every((v, i) => v === this.target[i])) return;
    this.pending = undefined;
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
    if (this.pending && (!moving || Math.abs(this.position[0] - this.target[0]) < 2)) {
      const select = this.pending;
      this.pending = undefined;
      select();
    }
  }

  afterFocus(select: () => void) {
    if (this.frame) this.pending = select;
    else select();
  }

  redraw() {
    if (this.position.length) this.draw(this.position);
  }

  clear() {
    this.pending = undefined;
    cancelAnimationFrame(this.frame);
    this.frame = 0;
    this.position = [];
    this.target = [];
  }
}

export class LaunchCover {
  private layers: { art: HTMLElement; echo?: HTMLElement }[] = [];

  readonly node = document.createElement("div");
  private animations: Animation[] = [];
  private veil = document.createElement("div");

  constructor(home: Home | undefined, title: string, private animate: boolean) {
    this.node.className = "launch-cover";
    this.veil.style.cssText = "position:absolute;inset:0;background:black";
    this.node.append(this.veil);
    this.node.setAttribute("role", "status");
    this.node.setAttribute("aria-label", "Launching " + title);
    if (home) {
      const stage = home.node.cloneNode(false) as HTMLElement;
      stage.style.background = "transparent";
      stage.removeAttribute("data-blur");
      const tile = home.preview();
      if (tile) this.capture(stage, tile.icon, tile.origin);
      const logo = home.node.querySelector(".logo");
      if (logo) this.capture(stage, logo.cloneNode(true) as HTMLElement, logo.getBoundingClientRect());
      this.node.append(stage);
    }
    if (!this.layers.length) {
      const fallback = document.createElement("div");
      fallback.className = "launch-title";
      fallback.textContent = title || "Launching…";
      this.node.append(fallback);
      this.layers.push({ art: fallback });
    }
    if (animate) {
      this.veil.style.opacity = "0";
      queueMicrotask(() => { if (this.node.isConnected) this.play(); });
    }
  }

  private capture(stage: HTMLElement, artwork: HTMLElement, rect: DOMRect) {
    if (!rect.width || !rect.height) return;
    const art = document.createElement("div");
    art.className = "tile launch-art";
    art.setAttribute("data-selected", "");
    art.style.cssText = `position:absolute;left:${rect.left}px;top:${rect.top}px;width:${rect.width}px;height:${rect.height}px;--inset:0px`;
    artwork.style.width = artwork.style.height = "100%";
    art.append(artwork);
    const echo = art.cloneNode(true) as HTMLElement;
    echo.style.opacity = "0";
    stage.append(art, echo);
    this.layers.push({ art, echo });
  }

  private play() {
    this.veil.style.opacity = "1";
    const fade = this.veil.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 240, easing: "ease-in-out" });
    this.animations.push(fade);
    fade.onfinish = () => {
      for (const { art, echo } of this.layers) {
        if (!echo) {
          this.pulse(art);
          continue;
        }
        const flash = echo.animate([{ opacity: 0.7 }, { opacity: 0 }], { duration: 460 });
        const spread = echo.animate([{ transform: "scale(1)" }, { transform: "scale(1.55)" }],
          { duration: 460, easing: "cubic-bezier(0.333,0.667,0.667,1)" });
        this.animations.push(flash, spread);
        flash.onfinish = () => {
          echo.remove();
          this.pulse(art);
        };
      }
    };
  }

  private pulse(art: HTMLElement) {
    if (!art.isConnected) return;
    const pulse = art.animate([{ opacity: 1 }, { opacity: 0.68 }], { duration: 750, easing: "ease-in-out" });
    pulse.onfinish = () => { if (art.isConnected) pulse.reverse(); };
    this.animations.push(pulse);
  }

  reveal() {
    if (!this.animate) return this.dispose();
    const fade = this.node.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 360, easing: "ease-in-out" });
    this.animations.push(fade);
    fade.onfinish = () => this.dispose();
  }

  dispose() {
    for (const animation of this.animations) {
      animation.onfinish = null;
      animation.cancel();
    }
    this.animations = [];
    this.node.remove();
    this.layers = [];
  }
}
