  class DocumentTimeline extends AnimationTimeline {
    constructor({ originTime = 0 } = {}) { super(); this.originTime = originTime; }
    get currentTime() { return performance.now() - this.originTime; }
  }

  const documentTimeline = new DocumentTimeline();

  class AnimationPlaybackEvent extends Event {
    constructor(type, options = {}) {
      super(type, options);
      this.currentTime = options.currentTime ?? null;
      this.timelineTime = options.timelineTime ?? null;
    }
  }

  class Animation extends TimelinePlayback {
    static serial = 0;
    static spare = new WeakMap();
    static scheduled = new Map();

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
      if (!this.scrollLinked && (!easing.curve || duration < 1 || duration > 86400000 || timing.delay || timing.endDelay ||
          timing.iterations !== 1 || timing.iterationStart || timing.direction !== "normal" ||
          timing.localTime < 0 || timing.localTime > timing.duration)) return null;
      if (this.effect.composes || frames.length !== 2 || frames[0].computedOffset !== 0 || frames[1].computedOffset !== 1 ||
          frames[0].easing || !properties.size || !properties.isSubsetOf(EffectStack.composited)) return null;
      const reverse = !this.scrollLinked && this.rate < 0;
      const ordered = reverse ? [...frames].reverse() : frames;
      const opacity = properties.has("opacity") ? ordered.map(frame => Number(frame.opacity)) : null;
      if (opacity && !opacity.every(n => n >= 0 && n <= 1)) return null;
      const transform = properties.has("transform") ? Animation.transform(ordered, target) : null;
      if (properties.has("transform") && !transform) return null;
      if (this.scrollLinked) return { duration: 0, offset: 0, sample: timing.progress, opacity, transform, curve: AnimationEasing.curves.linear };
      const [x1, y1, x2, y2] = easing.curve;
      const offset = timing.localTime / timing.duration;
      return { duration, offset: reverse ? 1 - offset : offset, opacity, transform,
        curve: reverse ? [1 - x2, 1 - y2, 1 - x1, 1 - y1] : easing.curve };
    }

    static forTarget(target, subtree, pseudo = null) {
      const selector = PseudoTarget.parse(pseudo);
      const css = CSSDiscovery.read(target, !!subtree && !selector);
      const animations = [];
      const collect = subject => {
        if (css.has(subject.__id)) animations.push(...CSSDiscovery.list(subject));
        else CSSDiscovery.targets.delete(subject);
        const stack = EffectStack.targets.get(subject);
        if (stack) animations.push(...stack.items);
      };
      const append = element => {
        collect(element);
        if (!subtree || !(element instanceof Element)) return;
        for (const name of ["::before", "::after"]) {
          const existing = PseudoTarget.targets.get(element)?.get(name);
          if (existing || css.has(element.__id) && getComputedStyle(element, name).animationName) {
            collect(existing ?? PseudoTarget.for(element, name));
          }
        }
      };
      if (selector) collect(PseudoTarget.for(target, selector));
      else {
        append(target);
        if (subtree) for (const child of target.querySelectorAll("*")) append(child);
      }
      return animations;
    }

    constructor(effect, timeline = documentTimeline) {
      super(effect, timeline);
      this.id = "";
      effect.animation = this;
      this.readiness = null;
      this.replaceState = "active";
      this.rate = 1;
      this.start = null;
      this.hold = null;
    }

    notify(type) {
      const event = new AnimationPlaybackEvent(type, { currentTime: this.currentTime, timelineTime: this.timeline?.currentTime });
      queueMicrotask(() => this.dispatchEvent(event));
    }

    get pending() { return this.readiness !== null; }
    get ready() { return this.readyPromise ??= Promise.resolve(this); }
    get finished() {
      if (!this.completion) {
        this.completion = Promise.withResolvers();
        if (this.playState === "finished") this.completion.resolve(this);
        this.completion.promise.catch(() => {});
      }
      return this.completion.promise;
    }

    defer() {
      if (this.pending) return;
      this.readiness = Promise.withResolvers();
      this.readyPromise = this.readiness.promise;
      this.readyPromise.catch(() => {});
    }

    settle(error) {
      if (!this.pending) return;
      if (error) {
        this.readiness.reject(error);
        this.readyPromise = null;
      } else this.readiness.resolve(this);
      this.readiness = null;
    }

    persist() {
      this.replaceState = "persisted";
      this.sync();
    }

    get playbackRate() { return this.rate; }
    set playbackRate(rate) {
      if (!Number.isFinite(rate)) throw new TypeError("Invalid playback rate");
      const time = this.localTime;
      this.rate = rate;
      if (this.playState === "running" && time !== null) this.seek(time);
    }
    updatePlaybackRate(rate) {
      if (!Number.isFinite(rate)) throw new TypeError("Invalid playback rate");
      if (this.playState === "running") this.defer();
      this.playbackRate = rate;
    }

    play() {
      if (this.playState === "running") return;
      const end = this.endTime;
      if (this.scrollLinked && !Number.isFinite(end)) throw new TypeError("Scroll timelines require a finite effect");
      const align = this.scrollLinked && this.playState !== "paused";
      const time = align ? null : this.localTime;
      if (this.playState === "finished") this.completion = null;
      if (this.replaceState === "removed") this.replaceState = "active";
      this.defer();
      this.playState = "running";
      if (align) {
        this.start = this.rate < 0 ? end : 0;
        this.sync();
      } else if (this.rate < 0) this.seek(time === null || time <= 0 ? end : time);
      else this.seek(time === null || time >= end ? 0 : time);
    }

    pause() {
      if (this.playState === "paused") return;
      this.defer();
      const time = this.localTime ?? (this.rate < 0 ? this.endTime : 0);
      if (this.playState === "finished") this.completion = null;
      this.playState = "paused";
      this.seek(time);
    }

    reverse() {
      if (this.rate >= 0 && !Number.isFinite(this.endTime) && !(this.localTime > 0)) {
        throw new DOMException("Cannot reverse from an infinite end", "InvalidStateError");
      }
      this.updatePlaybackRate(-this.rate || -1);
      this.play();
    }

    finish() {
      if (this.playState === "finished") return;
      const end = this.rate < 0 ? 0 : this.endTime;
      if (!this.rate || !Number.isFinite(end)) throw new DOMException("Cannot finish animation", "InvalidStateError");
      this.hold = end;
      this.start = null;
      this.playState = "finished";
      this.settle();
      this.sync();
      this.completion?.resolve(this);
      this.notify("finish");
      EffectStack.targets.get(this.effect.subject)?.cleanup();
    }

    cancel() {
      if (this.playState === "idle") return;
      this.start = this.hold = null;
      this.playState = "idle";
      const error = new DOMException("Animation cancelled", "AbortError");
      this.settle(error);
      this.sync();
      this.completion?.reject(error);
      this.completion = null;
      this.notify("cancel");
    }

    retarget(old) {
      const stack = EffectStack.targets.get(old);
      if (stack?.items.delete(this)) stack.render();
      this.sync();
    }

    commitStyles() {
      if (this.effect.pseudoElement) throw new DOMException("Pseudo-elements have no inline style", "NoModificationAllowedError");
      const element = this.effect.target;
      const computed = getComputedStyle(element);
      const progress = this.effect.computed().progress;
      const endpoint = !this.effect.composes && this.effect.frames.find(frame => frame.computedOffset === progress);
      for (const name of this.effect.properties) {
        const value = endpoint?.[dashToCamel(name)] ?? endpoint?.[name] ?? computed.getPropertyValue(name);
        element.style.setProperty(name, value);
      }
    }

    sync(fallback = false) {
      const target = this.effect.subject;
      if (this.ticket) {
        ops.op_dom_playback(target.__id, this.ticket, null);
        Animation.scheduled.delete(this.ticket);
        this.ticket = null;
      }
      const timing = this.effect.computed();
      if (this.scrollLinked || this.scrollRef) this.updateScroll(timing);
      const playing = !!this.timeline && !this.scrollLinked && this.playState === "running" && this.rate !== 0;
      const keep = this.replaceState !== "removed" && this.playState !== "idle" &&
        (this.playState !== "finished" || timing.progress !== null);
      this.native = false;
      if (!keep) {
        this.release();
        const stack = EffectStack.targets.get(target);
        stack?.items.delete(this);
        stack?.render();
        return;
      }

      const stack = EffectStack.for(target);
      const useCSS = fallback || !!this.effect.pseudoElement || stack.overlaps(this);
      if (this.scrollLinked ? timing.progress !== null : playing || this.pending) {
        this.schedule(timing, playing, useCSS);
      }
      if (this.native || timing.localTime === null || this.scrollLinked && timing.progress === null) {
        this.release();
        this.declaration = "";
      } else this.mount(timing, playing);
      stack.items.add(this);
      stack.render();
    }

    schedule(timing, playing, fallback) {
      const remaining = (this.rate < 0 ? -timing.localTime : timing.endTime - timing.localTime) / this.rate;
      this.hasDeadline = playing && Number.isFinite(remaining);
      const motion = !fallback && (playing || this.scrollLinked) ? this.motion(timing) : null;
      if (!this.hasDeadline && !this.pending && !motion) return;
      this.ticket = ++Animation.serial;
      this.native = ops.op_dom_playback(this.effect.target.__id, this.ticket, {
        ready: this.pending, remaining: this.hasDeadline ? Math.max(0, remaining) : null, motion,
      });
      if (this.native || this.pending || this.hasDeadline) Animation.scheduled.set(this.ticket, this);
      else this.ticket = null;
    }

    mount(timing, playing) {
      const { target, css } = this.effect;
      const doc = target.ownerDocument;
      if (!this.scrollLinked || !this.rule || this.ruleCss !== css) {
        this.release();
        this.ruleName = "polymer-wa-" + ++Animation.serial;
        this.ruleCss = css;
        this.rule = Animation.installRule(doc, "@keyframes " + this.ruleName + "{" + css + "}");
      }
      const name = this.ruleName;
      const speed = playing ? Math.abs(this.rate) : 1;
      const reverse = playing && this.rate < 0;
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
        Animation.spare.getOrInsertComputed(doc, () => []).push(rule);
      }));
    }
  }
  defineEventHandler(Animation.prototype, "remove");
  defineEventHandler(Animation.prototype, "finish");
  defineEventHandler(Animation.prototype, "cancel");
