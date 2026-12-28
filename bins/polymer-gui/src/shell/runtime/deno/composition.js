  class EffectStack {
    static rules = new WeakMap();
    static number = /-?(?:\d*\.)?\d+(?:e[+-]?\d+)?/gi;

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
        (rate < 0 ? -local : item.effect.computed().endTime - local) / rate)) : 0;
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

    static append(target, items, declarations) {
      const previous = EffectStack.rules.get(target);
      if (previous) {
        Animation.releaseRule(previous);
        EffectStack.rules.delete(target);
      }
      if (items.size < 2) return;
      const properties = new Map();
      for (const item of items) for (const key of item.effect.properties) {
        if (!properties.has(key)) properties.set(key, []);
        properties.get(key).push(item);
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
      if (css) EffectStack.rules.set(target, Animation.installRule(target.ownerDocument, css));
    }
  }
