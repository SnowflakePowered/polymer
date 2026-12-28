  class EffectStack {
    static targets = new WeakMap();
    static composited = new Set(["opacity", "transform"]);
    static number = /-?(?:\d*\.)?\d+(?:e[+-]?\d+)?/gi;

    static for(target) {
      return this.targets.getOrInsertComputed(target, element => new EffectStack(element));
    }

    constructor(target) {
      this.target = target;
      this.items = new Set();
      this.overrides = Object.create(null);
      this.ownedCSS = null;
    }

    overlaps(item) {
      let conflict = false;
      for (const peer of this.items) {
        if (peer === item || peer.effect.properties.isDisjointFrom(item.effect.properties)) continue;
        conflict = true;
        if (peer.native) peer.sync(true);
      }
      return conflict;
    }

    resetCSS() {
      if (this.ownedCSS === null) return;
      this.ownedCSS = null;
      for (const item of this.items) if (item instanceof CSSAnimation) item.cancel();
      this.render();
    }

    cleanup() {
      if (this.items.size < 2) return;
      const covered = new Set();
      for (const item of [...this.items].reverse()) {
        if (item.scrollLinked || item.playState !== "finished" || item.effect.computed().progress === null) continue;
        const properties = item.effect.properties;
        if (item.replaceState === "active" && properties.isSubsetOf(covered)) {
          item.replaceState = "removed";
          item.sync();
          item.notify("remove");
        } else if (!item.effect.composes) {
          for (const name of properties) covered.add(name);
        }
      }
    }

    render() {
      const { target, items, ownedCSS, overrides } = this;
      const declarations = [];
      let opacity = false, transform = false, promote = false;
      for (const item of items) {
        const { properties } = item.effect;
        if (item.native) {
          opacity ||= properties.has("opacity");
          transform ||= properties.has("transform");
        } else declarations.push(item.declaration);
        promote ||= !properties.isDisjointFrom(EffectStack.composited);
      }
      this.compose(declarations);
      const animation = declarations.length > 0 || ownedCSS !== null;
      let css = "-";
      if (animation || overrides.animation) {
        const base = ownedCSS ?? target.style.animation;
        if (base) declarations.unshift(base);
        css = declarations.filter(Boolean).join(", ") || (ownedCSS === null ? "" : "none");
      }
      if (target instanceof PseudoTarget) target.render(css);
      else ops.op_dom_animation(target.__id, css, promote ? "transform, opacity" : target.style.willChange,
        opacity ? "1" : overrides.opacity ? target.style.opacity : "-",
        transform ? "none" : overrides.transform ? target.style.transform : "-");
      overrides.opacity = opacity;
      overrides.transform = transform;
      overrides.animation = animation;
      if (!items.size && ownedCSS === null) EffectStack.targets.delete(target);
    }

    static track(item, property) {
      const { frames, composite } = item.effect;
      const values = [];
      for (const frame of frames) {
        const value = frame[dashToCamel(property)] ?? frame[property];
        if (value == null) continue;
        const operation = !frame.composite || frame.composite === "auto" ? composite : frame.composite;
        const text = KeyframeEffect.value(value);
        const parts = text.split(EffectStack.number);
        if (parts.length < 2 || /(?:url|var|calc|rgb|hsl)\(|#/.test(text)) return null;
        if (values.length && (values[0].operation !== operation || values[0].parts.join("?") !== parts.join("?"))) return null;
        let easing;
        if (frame.easing) {
          try { easing = new AnimationEasing(frame.easing); }
          catch { return null; }
        }
        values.push({ offset: frame.computedOffset, parts, operation, numbers: text.match(EffectStack.number).map(Number), easing });
      }
      if (values[0]?.offset !== 0 || values.at(-1).offset !== 1) return null;
      return { item, values, local: item.localTime, rate: !item.scrollLinked && item.playState === "running" ? item.playbackRate : 0 };
    }

    static sample({ item, values, local, rate }, time) {
      const { progress } = item.effect.timingAt(local + rate * time);
      if (progress === null) return null;
      let i = 1;
      while (i < values.length - 1 && progress >= values[i].offset) i++;
      const a = values[i - 1], b = values[i];
      const fraction = b.offset === a.offset ? 1 : (progress - a.offset) / (b.offset - a.offset);
      const t = a.easing ? a.easing.sample(fraction) : fraction;
      return { parts: a.parts, operation: a.operation,
        numbers: a.numbers.map((n, j) => n + (b.numbers[j] - n) * t) };
    }

    static combine(tracks, property, time) {
      const result = [];
      for (const track of tracks) {
        const sample = EffectStack.sample(track, time);
        if (!sample) continue;
        if (sample.operation === "replace") result.length = 0;
        const previous = result.at(-1);
        if (!previous || property === "transform" && sample.operation === "add") {
          result.push(sample);
          continue;
        }
        if (previous.parts.join("?") !== sample.parts.join("?")) return null;
        previous.numbers = previous.numbers.map((n, i) =>
          n + sample.numbers[i] - Number(property === "transform" && /scale[XY]?\($/.test(previous.parts[i])));
      }
      if (!result.length) return null;
      const value = result.map(({ parts, numbers }) =>
        numbers.reduce((s, n, i) => s + n + parts[i + 1], parts[0])).join(" ");
      return property + ":" + value + ";animation-composition:" + result[0].operation;
    }

    static keyframes(items, property) {
      const tracks = items.map(item => EffectStack.track(item, property));
      if (tracks.some(track => !track)) return null;
      const moving = tracks.filter(track => track.rate);
      const duration = moving.length ? Math.min(...moving.map(({ item, local, rate }) =>
        (rate < 0 ? -local : item.endTime - local) / rate)) : 0;
      if (!Number.isFinite(duration) || duration < 0) return null;
      const count = Math.min(240, Math.max(1, Math.ceil(duration / 8)));
      let css = "";
      for (let i = 0; i <= count; i++) {
        const rule = EffectStack.combine(tracks, property, Math.max(0, Math.min(duration - 0.001, duration * i / count)));
        if (!rule) return null;
        css += i * 100 / count + "%{" + rule + "}";
      }
      return { css, duration };
    }

    compose(declarations) {
      const { items, target } = this;
      if (this.rule) Animation.releaseRule(this.rule);
      this.rule = null;
      if (items.size < 2) return;
      const properties = new Map();
      for (const item of items) for (const key of item.effect.properties) {
        properties.getOrInsertComputed(key, () => []).push(item);
      }
      let css = "";
      for (const [property, group] of properties) {
        if (group.length < 2 || !group.at(-1).effect.composes) continue;
        const result = EffectStack.keyframes(group, property);
        if (!result) continue;
        const name = "polymer-stack-" + ++Animation.serial;
        css += "@keyframes " + name + "{" + result.css + "}";
        declarations.push(name + " " + Math.max(1, result.duration) + "ms linear both");
      }
      if (css) this.rule = Animation.installRule(target.ownerDocument, css);
    }
  }
