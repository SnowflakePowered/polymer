  class DocumentTimeline {
    constructor({ originTime = 0 } = {}) { this.originTime = originTime; }
    get currentTime() { return performance.now() - this.originTime; }
  }

  const documentTimeline = new DocumentTimeline();
  const animationTargets = new WeakMap();

  class AnimationPlaybackEvent extends Event {
    constructor(type, options = {}) {
      super(type, options);
      this.currentTime = options.currentTime ?? null;
      this.timelineTime = options.timelineTime ?? null;
    }
  }

  class Animation extends EventTarget {
    static serial = 0;
    static spare = new WeakMap();
    static scheduled = new Map();
    static overrides = new WeakMap();

    static dispatch(events) {
      for (const [id, event] of events) {
        const item = Animation.scheduled.get(id);
        if (!item) continue;
        if (event === "fallback") item.sync(true);
        else if (event === "finish") item.finish();
        else {
          item.settle();
          if (!item.hasDeadline) Animation.scheduled.delete(id);
        }
      }
    }

    static cleanup(target) {
      const covered = new Set();
      for (const item of [...(animationTargets.get(target) ?? [])].reverse()) {
        if (item.playState !== "finished" || item.effect.getComputedTiming().progress === null) continue;
        const properties = item.effect.properties;
        if (item.replaceState === "active" && [...properties].every(name => covered.has(name))) {
          item.replaceState = "removed";
          item.sync();
          item.notify("remove");
        } else if (!item.effect.composes) {
          for (const name of properties) covered.add(name);
        }
      }
    }

    static transform(frames, target) {
      const parsed = frames.map(frame => /^(translate[XY]|scale)\(\s*([-+.\deE]+)(%|px|rem)?\s*\)$/.exec(frame.transform));
      const [first, last] = parsed;
      if (!first || !last || first[1] !== last[1] || first[3] !== last[3]) return null;
      const unit = first[3], key = first[1];
      if (key === "scale" ? unit : !unit) return null;
      const factor = unit === "rem" ? parseFloat(getComputedStyle(target.ownerDocument.documentElement).fontSize) : 1;
      const values = parsed.map(match => Number(match[2]) * factor);
      if (!values.every(Number.isFinite)) return null;
      return { [unit === "%" ? key.replace("translate", "percent") : key]: values };
    }

    motion(timing) {
      const { frames, properties, target, easing } = this.effect;
      const duration = timing.duration / Math.abs(this.rate);
      if (this.effect.composes || !easing.curve || duration < 1 || duration > 86400000 || timing.delay || timing.endDelay ||
          timing.iterations !== 1 || timing.iterationStart || timing.direction !== "normal" ||
          timing.localTime < 0 || timing.localTime > timing.duration ||
          frames.length !== 2 || frames[0].computedOffset !== 0 || frames[1].computedOffset !== 1 ||
          frames[0].easing || !properties.size || [...properties].some(name => name !== "transform" && name !== "opacity")) return null;
      const reverse = this.rate < 0;
      const ordered = reverse ? [...frames].reverse() : frames;
      const opacity = properties.has("opacity") ? ordered.map(frame => Number(frame.opacity)) : null;
      if (opacity && !opacity.every(n => n >= 0 && n <= 1)) return null;
      const transform = properties.has("transform") ? Animation.transform(ordered, target) : null;
      if (properties.has("transform") && !transform) return null;
      const [x1, y1, x2, y2] = easing.curve;
      const offset = timing.localTime / timing.duration;
      return { duration, offset: reverse ? 1 - offset : offset, opacity, transform,
        curve: reverse ? [1 - x2, 1 - y2, 1 - x1, 1 - y1] : easing.curve };
    }

    static render(target) {
      const items = animationTargets.get(target);
      if (!items) return;
      const declarations = [target.style.animation];
      const previous = Animation.overrides.get(target);
      const native = new Set();
      let promote = false;
      for (const item of items) {
        if (item.native) for (const name of item.effect.properties) native.add(name);
        else declarations.push(item.declaration);
        promote ||= item.effect.properties.has("transform") || item.effect.properties.has("opacity");
      }
      EffectStack.append(target, items, declarations);
      if (declarations.length > 1) native.add("animation");
      const css = native.has("animation") || previous?.has("animation") ? declarations.filter(Boolean).join(", ") : "-";
      ops.op_dom_animation(target.__id, css,
        promote ? "transform, opacity" : target.style.willChange,
        native.has("opacity") ? "1" : previous?.has("opacity") ? target.style.opacity : "-",
        native.has("transform") ? "none" : previous?.has("transform") ? target.style.transform : "-");
      if (native.size) Animation.overrides.set(target, native);
      else Animation.overrides.delete(target);
      if (!items.size) animationTargets.delete(target);
    }

    static forTarget(target, subtree) {
      const css = CSSDiscovery.read(target, !!subtree);
      const animations = [];
      const append = element => {
        if (css.has(element.__id)) animations.push(...CSSDiscovery.list(element));
        else CSSDiscovery.targets.delete(element);
        const group = animationTargets.get(element);
        if (group) animations.push(...group);
      };
      append(target);
      if (subtree) for (const child of target.querySelectorAll("*")) append(child);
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
      this.replaceState = "active";
      this.playState = "idle";
      this.rate = 1;
      this.start = null;
      this.hold = null;
      this.renew();
    }

    notify(type) {
      const event = new AnimationPlaybackEvent(type, { currentTime: this.currentTime, timelineTime: this.timeline.currentTime });
      queueMicrotask(() => this.dispatchEvent(event));
    }

    defer() {
      if (this.pending) return;
      this.pending = true;
      this.ready = new Promise((resolve, reject) => { this.accept = resolve; this.abort = reject; });
      this.ready.catch(() => {});
    }

    settle(error) {
      if (!this.pending) return;
      this.pending = false;
      if (error) {
        this.abort(error);
        this.ready = Promise.resolve(this);
      } else this.accept(this);
    }

    persist() {
      this.replaceState = "persisted";
      this.sync();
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
      if (!Number.isFinite(time)) throw new TypeError("Invalid start time");
      this.start = time;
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
    updatePlaybackRate(rate) {
      if (!Number.isFinite(rate)) throw new TypeError("Invalid playback rate");
      if (this.playState === "running") this.defer();
      this.playbackRate = rate;
    }

    play() {
      if (this.playState === "running") return;
      const end = this.effect.getComputedTiming().endTime;
      let time = this.currentTime;
      if (this.rate < 0 && (time === null || time <= 0)) time = end;
      else if (time === null || time >= end && this.rate >= 0) time = 0;
      if (this.playState === "finished") this.renew();
      if (this.replaceState === "removed") this.replaceState = "active";
      this.defer();
      this.playState = "running";
      this.currentTime = time;
    }

    pause() {
      if (this.playState === "paused") return;
      this.defer();
      const time = this.currentTime ?? (this.rate < 0 ? this.effect.getComputedTiming().endTime : 0);
      if (this.playState === "finished") this.renew();
      this.playState = "paused";
      this.currentTime = time;
    }

    reverse() {
      if (this.rate >= 0 && !Number.isFinite(this.effect.getComputedTiming().endTime) && !(this.currentTime > 0)) {
        throw new DOMException("Cannot reverse from an infinite end", "InvalidStateError");
      }
      this.updatePlaybackRate(-this.rate || -1);
      this.play();
    }

    finish() {
      if (this.playState === "finished") return;
      const end = this.rate < 0 ? 0 : this.effect.getComputedTiming().endTime;
      if (!this.rate || !Number.isFinite(end)) throw new DOMException("Cannot finish animation", "InvalidStateError");
      this.hold = end;
      this.start = null;
      this.playState = "finished";
      this.settle();
      this.sync();
      this.resolve(this);
      this.notify("finish");
      Animation.cleanup(this.effect.target);
    }

    cancel() {
      if (this.playState === "idle") return;
      this.start = this.hold = null;
      this.playState = "idle";
      const error = new DOMException("Animation cancelled", "AbortError");
      this.settle(error);
      this.sync();
      this.reject(error);
      this.renew();
      this.notify("cancel");
    }

    commitStyles() {
      const element = this.effect.target;
      const computed = getComputedStyle(element);
      const progress = this.effect.getComputedTiming().progress;
      const endpoint = !this.effect.composes && this.effect.frames.find(frame => frame.computedOffset === progress);
      for (const name of this.effect.properties) {
        const value = endpoint?.[dashToCamel(name)] ?? endpoint?.[name] ?? computed.getPropertyValue(name);
        element.style.setProperty(name, value);
      }
    }

    sync(fallback = false) {
      const { target, properties } = this.effect;
      if (this.ticket) {
        ops.op_dom_playback(target.__id, this.ticket, null);
        Animation.scheduled.delete(this.ticket);
        this.ticket = null;
      }
      const timing = this.effect.getComputedTiming();
      const playing = this.playState === "running" && this.rate !== 0;
      const keep = this.replaceState !== "removed" && this.playState !== "idle" &&
        (this.playState !== "finished" || timing.progress !== null);
      const peers = animationTargets.get(target);
      this.native = false;
      if (keep) {
        if (!fallback) for (const peer of peers ?? []) {
          if (peer !== this && [...properties].some(name => peer.effect.properties.has(name))) {
            fallback = true;
            if (peer.native) peer.sync(true);
          }
        }
        if (playing || this.pending) this.schedule(timing, playing, fallback);
        if (this.native) this.release();
        else this.mount(timing, playing);
        if (!peers) animationTargets.set(target, new Set());
        animationTargets.get(target).add(this);
      } else {
        peers?.delete(this);
        this.release();
      }
      Animation.render(target);
    }

    schedule(timing, playing, fallback) {
      const remaining = (this.rate < 0 ? -timing.localTime : timing.endTime - timing.localTime) / this.rate;
      this.hasDeadline = playing && Number.isFinite(remaining);
      if (!this.hasDeadline && !this.pending) return;
      this.ticket = ++Animation.serial;
      const motion = !fallback && playing ? this.motion(timing) : null;
      this.native = ops.op_dom_playback(this.effect.target.__id, this.ticket, {
        ready: this.pending, remaining: this.hasDeadline ? Math.max(0, remaining) : null, motion,
      });
      Animation.scheduled.set(this.ticket, this);
    }

    mount(timing, playing) {
      const { target, css } = this.effect;
      const doc = target.ownerDocument;
      const name = "polymer-wa-" + ++Animation.serial;
      this.release();
      this.rule = Animation.installRule(doc, "@keyframes " + name + "{" + css + "}");
      const speed = Math.abs(this.rate) || 1;
      const reverse = this.rate < 0;
      const directions = { normal: "reverse", reverse: "normal", alternate: "alternate-reverse", "alternate-reverse": "alternate" };
      const fills = { auto: "none", backwards: "forwards", forwards: "backwards", both: "both", none: "none" };
      const shift = timing.iterationStart * timing.duration;
      let iterations = timing.iterations + timing.iterationStart;
      let delay = timing.delay - timing.localTime - shift;
      let direction = timing.direction;
      if (reverse) {
        iterations = Math.ceil(Number.isFinite(iterations) ? iterations : -delay / timing.duration);
        delay = -delay - iterations * timing.duration;
        if (!direction.startsWith("alternate") || iterations % 2) direction = directions[direction];
      }
      this.declaration = [name, timing.duration / speed + "ms", timing.easing, delay / speed + "ms",
        iterations === Infinity ? "infinite" : iterations, direction,
        reverse ? fills[timing.fill] : timing.fill === "auto" ? "none" : timing.fill, playing ? "running" : "paused"].join(" ");
    }

    static installRule(doc, css) {
      const rule = Animation.spare.get(doc)?.pop() ?? doc.createElement("style");
      rule.textContent = css;
      doc.head.appendChild(rule);
      return rule;
    }

    release() {
      if (this.rule) Animation.releaseRule(this.rule);
      this.rule = null;
    }

    static releaseRule(rule) {
      requestAnimationFrame(() => requestAnimationFrame(() => {
        rule.remove();
        const doc = rule.ownerDocument;
        if (!Animation.spare.has(doc)) Animation.spare.set(doc, []);
        Animation.spare.get(doc).push(rule);
      }));
    }
  }
  defineEventHandler(Animation.prototype, "remove");
  defineEventHandler(Animation.prototype, "finish");
  defineEventHandler(Animation.prototype, "cancel");
