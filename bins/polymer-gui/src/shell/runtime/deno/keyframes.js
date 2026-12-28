  class AnimationEasing {
    static curves = {
      linear: [0, 0, 1, 1], ease: [0.25, 0.1, 0.25, 1],
      "ease-in": [0.42, 0, 1, 1], "ease-out": [0, 0, 0.58, 1], "ease-in-out": [0.42, 0, 0.58, 1],
    };

    constructor(text) {
      const name = text.trim().toLowerCase();
      if (Object.hasOwn(AnimationEasing.curves, name)) {
        this.curve = AnimationEasing.curves[name];
        return;
      }
      if (name.startsWith("cubic-bezier(") && name.endsWith(")")) {
        const points = name.slice(13, -1).split(",").map(Number);
        if (points.length === 4 && points.every(Number.isFinite) && [points[0], points[2]].every(v => v >= 0 && v <= 1)) {
          this.curve = points;
          return;
        }
      }
      const steps = /^steps\((\d+)(?:,\s*(?:jump-)?(start|end|both|none))?\)$/.exec(name);
      if (steps || name === "step-start" || name === "step-end") {
        this.count = steps ? Number(steps[1]) : 1;
        this.jump = steps ? steps[2] ?? "end" : name.slice(5);
        if (this.count > (this.jump === "none" ? 1 : 0)) return;
      }
      if (name.startsWith("linear(") && name.endsWith(")")) {
        this.points = AnimationEasing.linearStops(name.slice(7, -1));
        return;
      }
      throw new TypeError("Invalid animation easing");
    }

    static linearStops(text) {
      const stops = [];
      for (const part of text.split(",")) {
        const [value, ...positions] = part.trim().split(/\s+/);
        if (!value || !Number.isFinite(Number(value)) || positions.length > 2) throw new TypeError("Invalid linear stop");
        if (!positions.length) stops.push({ y: Number(value) });
        for (const percent of positions) {
          const x = Number(percent.slice(0, -1)) / 100;
          if (!percent.endsWith("%") || percent.length < 2 || !Number.isFinite(x)) throw new TypeError("Invalid linear position");
          stops.push({ x, y: Number(value) });
        }
      }
      if (stops.length < 2) throw new TypeError("Not enough linear stops");
      stops[0].x ??= 0;
      stops.at(-1).x ??= 1;
      let left = 0;
      for (let i = 1; i < stops.length; i++) {
        if (stops[i].x === undefined) continue;
        const start = stops[left].x, end = stops[i].x = Math.max(start, stops[i].x);
        for (let j = left + 1; j < i; j++) stops[j].x = start + (end - start) * (j - left) / (i - left);
        left = i;
      }
      return stops;
    }

    sample(x) {
      if (this.points) {
        const i = Math.max(0, Math.min(this.points.findLastIndex(stop => stop.x <= x), this.points.length - 2));
        const a = this.points[i], b = this.points[i + 1];
        if (a.x === b.x) return x < a.x ? a.y : b.y;
        return a.y + (b.y - a.y) * (x - a.x) / (b.x - a.x);
      }
      if (this.count) {
        const jumps = this.count + (this.jump === "both") - (this.jump === "none");
        return Math.min(1, (Math.floor(x * this.count) + Number(this.jump === "start" || this.jump === "both")) / jumps);
      }
      const [a, b, c, d] = this.curve;
      if (x === 0 || x === 1 || a === b && c === d) return x;
      const cubic = (t, u, v) => 3 * (1 - t) * t * ((1 - t) * u + t * v) + t ** 3;
      let low = 0, high = 1;
      for (let i = 0; i < 20; i++) {
        const mid = (low + high) / 2;
        if (cubic(mid, a, c) < x) low = mid;
        else high = mid;
      }
      return cubic((low + high) / 2, b, d);
    }
  }

  class KeyframeEffect {
    constructor(target, frames, options = {}) {
      this.target = target;
      this.pseudoElement = options?.pseudoElement ?? null;
      this.autoDuration = typeof options !== "number" && options?.duration == null;
      this.composite = options?.composite ?? "replace";
      this.timing = { delay: 0, endDelay: 0, duration: 0, iterations: 1, iterationStart: 0, direction: "normal", fill: "auto", easing: "linear" };
      this.updateTiming(typeof options === "number" ? { duration: options } : options);
      this.setKeyframes(frames);
    }

    get subject() { return this._subject; }
    get pseudoElement() { return this._pseudo; }
    set pseudoElement(value) {
      const pseudo = PseudoTarget.parse(value);
      if (this._pseudo === pseudo) return;
      const old = this._subject;
      this._pseudo = pseudo;
      this._subject = pseudo ? PseudoTarget.for(this.target, pseudo) : this.target;
      if (this.animation) this.animation.retarget(old);
    }

    get composite() { return this.operation; }
    set composite(value) {
      if (!["replace", "add", "accumulate"].includes(value)) throw new TypeError("Invalid animation composite");
      if (this.operation === value) return;
      this.operation = value;
      if (this.frames) this.setKeyframes(this.frames);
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
        composite: Array.isArray(input.composite) ? input.composite[i % input.composite.length] : input.composite,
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
      this.composes = false;
      this.css = this.frames.map(({ offset, computedOffset, easing, composite, ...values }) => {
        const operation = !composite || composite === "auto" ? this.composite : composite;
        if (!["replace", "add", "accumulate"].includes(operation)) throw new TypeError("Invalid keyframe composite");
        this.composes ||= operation !== "replace";
        const rules = ["animation-composition:" + operation];
        for (const [key, value] of Object.entries(values)) {
          if (value == null || key === "animationComposition" || key === "animation-composition" || !/^[a-zA-Z_-][\w-]*$/.test(key)) continue;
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
    getTiming() { return { ...this.timing, duration: this.autoDuration ? "auto" : this.timing.duration }; }

    updateTiming(options) {
      const next = { ...this.timing };
      const auto = options?.duration === undefined ? this.autoDuration : options.duration === "auto";
      for (const name of Object.keys(next)) {
        const value = options?.[name];
        if (value === undefined) continue;
        if (name === "duration" && value === "auto") { next.duration = 0; continue; }
        next[name] = typeof next[name] === "number" ? Number(value) : KeyframeEffect.value(value);
      }
      if (!(next.duration >= 0 && Number.isFinite(next.duration) && next.iterations >= 0 &&
          Number.isFinite(next.delay) && Number.isFinite(next.endDelay))) throw new TypeError("Invalid animation timing");
      if (!Number.isFinite(next.iterationStart) || next.iterationStart < 0 ||
          !["normal", "reverse", "alternate", "alternate-reverse"].includes(next.direction) ||
          !["auto", "both", "backwards", "forwards", "none"].includes(next.fill)) throw new TypeError("Invalid animation timing");
      this.easing = new AnimationEasing(next.easing);
      this.autoDuration = auto;
      this.timing = next;
      this.animation?.sync();
    }

    getComputedTiming() {
      const timing = this.computed();
      if (this.animation?.scrollLinked) {
        const end = timing.endTime;
        for (const key of ["duration", "delay", "endDelay", "localTime", "activeDuration", "endTime"]) {
          if (timing[key] !== null) timing[key] = CSS.percent(end ? timing[key] * 100 / end : 0);
        }
      }
      return timing;
    }

    computed() { return this.timingAt(this.animation?.localTime ?? null); }

    get duration() {
      return this.autoDuration && this.animation?.scrollLinked ? 100 / (this.timing.iterations || 1) : this.timing.duration;
    }
    get activeDuration() { return this.duration ? this.duration * this.timing.iterations : 0; }
    get endTime() { return Math.max(0, this.timing.delay + this.activeDuration + this.timing.endDelay); }

    timingAt(localTime) {
      const { delay, iterations, iterationStart, direction, fill } = this.timing;
      const { duration, activeDuration, endTime } = this;
      const backwards = this.animation?.playbackRate < 0;
      const start = Math.max(0, Math.min(endTime, delay));
      const end = Math.max(0, Math.min(endTime, delay + activeDuration));
      const before = backwards ? localTime <= start : localTime < start;
      const after = backwards ? localTime > end : localTime >= end;
      const active = localTime !== null && (!before || ["backwards", "both"].includes(fill)) &&
        (!after || ["forwards", "both"].includes(fill));
      const elapsed = Math.min(activeDuration, Math.max(0, localTime - delay));
      const position = iterationStart + (duration ? elapsed / duration : before ? 0 : iterations);
      const atEnd = !before && elapsed === activeDuration && iterations > 0 && Number.isInteger(position);
      const iteration = Math.max(0, Math.floor(position) - Number(atEnd));
      const reverse = direction === "reverse" || direction === "alternate" && iteration % 2 || direction === "alternate-reverse" && !(iteration % 2);
      const fraction = position - iteration;
      return { ...this.timing, duration, fill: fill === "auto" ? "none" : fill, activeDuration, endTime, localTime, currentIteration: active ? iteration : null,
        progress: active ? this.easing.sample(reverse ? 1 - fraction : fraction) : null };
    }
  }
