import { Color } from "@polymer-fe/theme-shell/color";
import type { Animation, PropertyValue, Storyboard } from "../theme/model";

export interface Animatable {
  get(name: string): PropertyValue | undefined;
  set(name: string, value: PropertyValue): void;
}

type Story = { animation: Animation; from: PropertyValue; to: PropertyValue; started: number };

const easings: Record<string, (t: number) => number> = {
  linear: t => t,
  easein: t => t * t,
  easeincubic: t => t * t * t,
  easeinquint: t => t ** 5,
  easeout: t => 1 - (1 - t) * (1 - t),
  easeoutcubic: t => 1 - (1 - t) ** 3,
  easeoutquint: t => 1 - (1 - t) ** 5,
  easeinout: t => t < 0.5 ? 2 * t * t : 1 - (-2 * t + 2) ** 2 / 2,
  easeinoutquint: t => t < 0.5 ? 16 * t ** 5 : 1 - (-2 * t + 2) ** 5 / 2,
  easeinoutcubic: t => t < 0.5 ? 4 * t ** 3 : 1 - (-2 * t + 2) ** 3 / 2,
  bump: t => Math.sin(t * Math.PI),
};

export class Ticker {
  private static animators = new Set<StoryboardAnimator>();
  private static last = 0;
  private static running = false;

  static add(animator: StoryboardAnimator) {
    Ticker.animators.add(animator);
    if (Ticker.running) return;
    Ticker.running = true;
    Ticker.last = performance.now();
    requestAnimationFrame(Ticker.frame);
  }

  static remove(animator: StoryboardAnimator) {
    Ticker.animators.delete(animator);
  }

  private static frame = (now: number) => {
    const elapsed = Math.min(now - Ticker.last, 100);
    Ticker.last = now;
    for (const animator of [...Ticker.animators]) {
      if (!animator.update(elapsed)) Ticker.animators.delete(animator);
    }
    Ticker.running = Ticker.animators.size > 0;
    if (Ticker.running) requestAnimationFrame(Ticker.frame);
  };
}

export class StoryboardAnimator {
  private time = 0;
  private stories: Story[] = [];
  private finished = new Set<Animation>();
  private initial: Map<string, PropertyValue> | null = null;
  private repeats = 0;

  constructor(private target: Animatable, readonly storyboard: Storyboard) {}

  static interpolate(from: PropertyValue, to: PropertyValue, t: number, property: string): PropertyValue {
    if (typeof from === "number" && typeof to === "number") {
      return property.toLowerCase().includes("color") ? Color.lerp(from, to, t) : from + (to - from) * t;
    }
    if (Array.isArray(from) && Array.isArray(to)) return from.map((value, index) => value + ((to[index] ?? value) - value) * t);
    return t >= 1 ? to : from;
  }

  start() {
    this.time = 0;
    this.repeats = 0;
    this.restart(0);
    Ticker.add(this);
  }

  stop(restore: boolean) {
    Ticker.remove(this);
    if (restore) this.initial?.forEach((value, name) => this.target.set(name, value));
    this.stories = [];
  }

  private restart(at: number) {
    this.time = at;
    this.stories = [];
    this.finished.clear();
    if (at === 0 && this.initial) {
      for (const [name, value] of this.initial) {
        if (!this.storyboard.animations.some(animation => animation.enabled && animation.begin === 0 && animation.property === name)) this.target.set(name, value);
      }
    }
  }

  private captureInitial() {
    this.initial = new Map();
    for (const animation of this.storyboard.animations) {
      const value = this.target.get(animation.property);
      if (animation.enabled && value !== undefined) this.initial.set(animation.property, value);
    }
  }

  private begin(animation: Animation) {
    const current = this.target.get(animation.property);
    const from = animation.from ?? current ?? animation.to;
    const to = animation.to ?? current ?? from;
    if (from === undefined || to === undefined) return;
    this.stories.push({ animation, from, to, started: animation.begin });
  }

  private value(story: Story) {
    const { animation } = story;
    const local = this.time - story.started;
    if (animation.duration <= 0) return { value: story.to, done: true };
    const cycle = animation.autoReverse ? animation.duration * 2 : animation.duration;
    const done = animation.repeat > 0 && local >= cycle * animation.repeat;
    const position = done ? cycle : local % cycle;
    const forward = position <= animation.duration;
    const t = Math.min(1, forward ? position / animation.duration : 2 - position / animation.duration);
    const eased = (easings[animation.easing] ?? easings.linear)(done && !animation.autoReverse ? 1 : t);
    return { value: StoryboardAnimator.interpolate(story.from, story.to, eased, animation.property), done };
  }

  update(elapsed: number) {
    if (!this.initial) this.captureInitial();
    this.time += elapsed;
    for (const animation of this.storyboard.animations) {
      if (!animation.enabled || this.finished.has(animation) || this.stories.some(story => story.animation === animation)) continue;
      if (this.time >= animation.begin) this.begin(animation);
    }
    for (const story of [...this.stories]) {
      const { value, done } = this.value(story);
      this.target.set(story.animation.property, value);
      if (!done) continue;
      this.finished.add(story.animation);
      this.stories.splice(this.stories.indexOf(story), 1);
    }
    const enabled = this.storyboard.animations.filter(animation => animation.enabled).length;
    if (enabled === 0) return false;
    if (this.finished.size < enabled) return true;
    this.repeats++;
    if (this.storyboard.repeat !== 0 && this.repeats >= this.storyboard.repeat) return false;
    this.restart(this.storyboard.repeatAt);
    return true;
  }
}
