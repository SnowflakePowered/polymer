  class DocumentTimeline {
    constructor({ originTime = 0 } = {}) { this.originTime = originTime; }
    get currentTime() { return performance.now() - this.originTime; }
  }

  const documentTimeline = new DocumentTimeline();
  const animationTargets = new WeakMap();

  class KeyframeEffect {
    constructor(target, frames, options = {}) {
      this.target = target;
      this.timing = { delay: 0, endDelay: 0, duration: 0, iterations: 1, direction: "normal", fill: "auto", easing: "linear" };
      this.updateTiming(typeof options === "number" ? { duration: options } : options);
      this.setKeyframes(frames);
    }

    static indexed(input) {
      const frames = new Map();
      for (const [name, raw] of Object.entries(input)) {
        if (["offset", "easing", "composite"].includes(name)) continue;
        const values = Array.isArray(raw) ? raw : [raw];
        values.forEach((value, i) => {
          const offset = values.length === 1 ? 1 : i / (values.length - 1);
          if (!frames.has(offset)) frames.set(offset, {});
          frames.get(offset)[name] = value;
        });
      }
      return [...frames.keys()].sort((a, b) => a - b).map((offset, i) => ({
        ...frames.get(offset),
        offset: Array.isArray(input.offset) ? input.offset[i] : offset,
        easing: Array.isArray(input.easing) ? input.easing[i % input.easing.length] : input.easing,
      }));
    }

    static value(value) {
      const text = String(value);
      if (/[{};\\]|\/\*/.test(text)) throw new TypeError("Invalid animation value");
      return text;
    }

    setKeyframes(input) {
      const frames = Array.isArray(input) ? input : KeyframeEffect.indexed(input ?? {});
      this.frames = frames.map(frame => ({ ...frame, computedOffset: frame.offset ?? null }));
      if (this.frames.length) {
        this.frames.at(-1).computedOffset ??= 1;
        this.frames[0].computedOffset ??= 0;
      }
      let start = 0;
      for (const [end, frame] of this.frames.entries()) {
        if (frame.computedOffset === null) continue;
        const low = Number(this.frames[start].computedOffset), high = Number(frame.computedOffset);
        if (!(high >= 0 && high <= 1 && high >= low)) throw new TypeError("Invalid keyframe offset");
        for (let i = start + 1; i < end; i++) this.frames[i].computedOffset = low + (high - low) * (i - start) / (end - start);
        start = end;
      }
      this.properties = new Set();
      this.css = this.frames.map(({ offset, computedOffset, easing, composite, ...values }) => {
        const rules = [];
        for (const [key, value] of Object.entries(values)) {
          if (value == null || !/^[a-zA-Z_-][\w-]*$/.test(key)) continue;
          const name = key.startsWith("--") ? key : camelToDash(key);
          this.properties.add(name);
          rules.push(name + ":" + KeyframeEffect.value(value));
        }
        if (easing) rules.push("animation-timing-function:" + KeyframeEffect.value(easing));
        return computedOffset * 100 + "%{" + rules.join(";") + "}";
      }).join("");
      this.animation?.sync();
    }

    getKeyframes() { return this.frames.map(frame => ({ ...frame })); }
    getTiming() { return { ...this.timing }; }

    updateTiming(options) {
      const next = { ...this.timing };
      for (const name of Object.keys(next)) {
        const value = options?.[name];
        if (value === undefined) continue;
        next[name] = typeof next[name] === "number" ? Number(value) : KeyframeEffect.value(value);
      }
      if (!(next.duration >= 0 && Number.isFinite(next.duration) && next.iterations >= 0 &&
          Number.isFinite(next.delay) && Number.isFinite(next.endDelay))) throw new TypeError("Invalid animation timing");
      this.timing = next;
      this.animation?.sync();
    }

    getComputedTiming() {
      const { delay, duration, iterations, endDelay, direction, fill } = this.timing;
      const activeDuration = duration ? duration * iterations : 0;
      const endTime = Math.max(0, delay + activeDuration + endDelay);
      const localTime = this.animation?.currentTime ?? null;
      const backwards = this.animation?.playbackRate < 0;
      const before = backwards ? localTime <= delay : localTime < delay;
      const after = backwards ? localTime > delay + activeDuration : localTime >= delay + activeDuration;
      const active = localTime !== null && (!before || ["backwards", "both"].includes(fill)) &&
        (!after || ["forwards", "both"].includes(fill));
      const position = duration ? Math.min(iterations, Math.max(0, (localTime - delay) / duration)) : iterations;
      const iteration = Math.max(0, position === iterations ? Math.ceil(position) - 1 : Math.floor(position));
      const reverse = direction === "reverse" || direction === "alternate" && iteration % 2 || direction === "alternate-reverse" && !(iteration % 2);
      const fraction = position - iteration;
      return { ...this.timing, activeDuration, endTime, localTime, currentIteration: active ? iteration : null,
        progress: active ? (reverse ? 1 - fraction : fraction) : null };
    }
  }

  class Animation extends EventTarget {
    static serial = 0;
    static spare = new WeakMap();
    static render(target) {
      const items = animationTargets.get(target);
      if (!items) return;
      const declarations = [target.style.animation];
      let promote = false;
      for (const item of items) {
        declarations.push(item.declaration);
        promote ||= item.effect.properties.has("transform") || item.effect.properties.has("opacity");
      }
      ops.op_dom_animation(target.__id, declarations.filter(Boolean).join(", "),
        promote ? "transform, opacity" : target.style.willChange);
      if (!items.size) animationTargets.delete(target);
    }

    static forTarget(target, subtree) {
      const animations = [...(animationTargets.get(target) ?? [])];
      if (subtree) for (const child of target.querySelectorAll("*")) {
        const group = animationTargets.get(child);
        if (group) animations.push(...group);
      }
      return animations;
    }

    constructor(effect, timeline = documentTimeline) {
      super();
      this.id = "";
      this.timeline = timeline;
      this.effect = effect;
      effect.animation = this;
      this.ready = Promise.resolve(this);
      this.pending = false;
      this.playState = "idle";
      this.rate = 1;
      this.start = null;
      this.hold = null;
      this.renew();
    }

    renew() {
      this.finished = new Promise((resolve, reject) => { this.resolve = resolve; this.reject = reject; });
      this.finished.catch(() => {});
    }

    get currentTime() { return this.start === null ? this.hold : (this.timeline.currentTime - this.start) * this.rate; }
    set currentTime(time) {
      if (!Number.isFinite(time)) throw new TypeError("Invalid animation time");
      if (this.playState === "finished") this.renew();
      if (this.playState !== "running") this.playState = "paused";
      this.hold = time;
      this.start = this.playState === "running" && this.rate ? this.timeline.currentTime - time / this.rate : null;
      this.sync();
    }
    get startTime() { return this.start; }
    set startTime(time) {
      if (time === null) return this.pause();
      if (this.playState === "finished") this.renew();
      this.start = Number(time);
      this.playState = "running";
      this.sync();
    }
    get playbackRate() { return this.rate; }
    set playbackRate(rate) {
      if (!Number.isFinite(rate)) throw new TypeError("Invalid playback rate");
      const time = this.currentTime;
      this.rate = rate;
      if (this.playState === "running") this.currentTime = time;
    }
    updatePlaybackRate(rate) { this.playbackRate = rate; }

    play() {
      if (this.playState === "running") return;
      const end = this.effect.getComputedTiming().endTime;
      let time = this.currentTime;
      if (this.rate < 0 && (time === null || time <= 0)) time = end;
      else if (time === null || time >= end && this.rate >= 0) time = 0;
      if (this.playState === "finished") this.renew();
      this.playState = "running";
      this.currentTime = time;
    }

    pause() {
      const time = this.currentTime ?? 0;
      if (this.playState === "finished") this.renew();
      this.playState = "paused";
      this.currentTime = time;
    }

    reverse() {
      this.playbackRate = -this.rate || -1;
      this.play();
    }

    finish() {
      if (this.playState === "finished") return;
      const end = this.rate < 0 ? 0 : this.effect.getComputedTiming().endTime;
      if (!this.rate || !Number.isFinite(end)) throw new DOMException("Cannot finish animation", "InvalidStateError");
      this.hold = end;
      this.start = null;
      this.playState = "finished";
      this.sync();
      this.resolve(this);
      this.dispatchEvent(new Event("finish"));
    }

    cancel() {
      if (this.playState === "idle") return;
      this.start = this.hold = null;
      this.playState = "idle";
      this.sync();
      this.reject(new DOMException("Animation cancelled", "AbortError"));
      this.renew();
      this.dispatchEvent(new Event("cancel"));
    }

    commitStyles() {
      const element = this.effect.target;
      const computed = getComputedStyle(element);
      const progress = this.effect.getComputedTiming().progress;
      const endpoint = this.effect.frames.find(frame => frame.computedOffset === progress);
      for (const name of this.effect.properties) {
        const value = endpoint?.[dashToCamel(name)] ?? endpoint?.[name] ?? computed.getPropertyValue(name);
        element.style.setProperty(name, value);
      }
    }

    sync() {
      clearTimeout(this.timer);
      const timing = this.effect.getComputedTiming();
      const playing = this.playState === "running" && this.rate !== 0;
      const keep = this.playState !== "idle" && (this.playState !== "finished" || timing.progress !== null);
      const { target } = this.effect;
      if (keep) {
        this.mount(timing, playing);
        if (!animationTargets.has(target)) animationTargets.set(target, new Set());
        animationTargets.get(target).add(this);
      } else {
        animationTargets.get(target)?.delete(this);
        this.release();
      }
      Animation.render(target);
      if (!playing) return;
      const remaining = (this.rate < 0 ? -timing.localTime : timing.endTime - timing.localTime) / this.rate;
      if (remaining > 2147483647 && Number.isFinite(remaining)) this.timer = setTimeout(() => this.sync(), 2147483647);
      else if (Number.isFinite(remaining)) this.timer = setTimeout(() => this.finish(), Math.max(0, remaining));
    }

    mount(timing, playing) {
      const { target, css } = this.effect;
      const doc = target.ownerDocument;
      const name = "polymer-wa-" + ++Animation.serial;
      this.release();
      this.rule = Animation.spare.get(doc)?.pop() ?? doc.createElement("style");
      this.rule.textContent = "@keyframes " + name + "{" + css + "}";
      doc.head.appendChild(this.rule);
      const speed = Math.abs(this.rate) || 1;
      const reverse = this.rate < 0;
      const directions = { normal: "reverse", reverse: "normal", alternate: "alternate-reverse", "alternate-reverse": "alternate" };
      const fills = { auto: "none", backwards: "forwards", forwards: "backwards", both: "both", none: "none" };
      const delay = reverse ? timing.localTime - timing.delay - timing.activeDuration : timing.delay - timing.localTime;
      this.declaration = [name, timing.duration / speed + "ms", timing.easing, delay / speed + "ms",
        timing.iterations === Infinity ? "infinite" : timing.iterations,
        reverse ? directions[timing.direction] : timing.direction,
        reverse ? fills[timing.fill] : timing.fill === "auto" ? "none" : timing.fill, playing ? "running" : "paused"].join(" ");
    }

    release() {
      const rule = this.rule;
      if (!rule) return;
      this.rule = null;
      requestAnimationFrame(() => requestAnimationFrame(() => {
        rule.remove();
        const doc = rule.ownerDocument;
        if (!Animation.spare.has(doc)) Animation.spare.set(doc, []);
        Animation.spare.get(doc).push(rule);
      }));
    }
  }
  defineEventHandler(Animation.prototype, "finish");
  defineEventHandler(Animation.prototype, "cancel");
