  class AnimationEvent extends Event {
    constructor(type, init = {}) {
      super(type, init);
      this.animationName = init.animationName ?? "";
      this.elapsedTime = init.elapsedTime ?? 0;
      this.pseudoElement = init.pseudoElement ?? "";
    }
  }

  class TransitionEvent extends Event {
    constructor(type, init = {}) {
      super(type, init);
      this.propertyName = init.propertyName ?? "";
      this.elapsedTime = init.elapsedTime ?? 0;
      this.pseudoElement = init.pseudoElement ?? "";
    }
  }

  class CSSKeyframeEffect extends KeyframeEffect {
    getKeyframes() {
      const name = this.animation.animationName;
      if (!name) return super.getKeyframes();
      const frames = new Map();
      for (const [offset, text] of ops.op_dom_css_keyframes(this.target.__id, name)) {
        const frame = frames.get(offset) ?? { offset, computedOffset: offset, easing: this.frameEasing, composite: "auto" };
        for (const [key, value] of parseDeclarations(text)) {
          if (key === "animation-timing-function") frame.easing = value;
          else if (key === "animation-composition") frame.composite = value;
          else frame[key.startsWith("--") ? key : dashToCamel(key)] = value;
        }
        frames.set(offset, frame);
      }
      return [...frames.values()].sort((a, b) => a.offset - b.offset);
    }
  }

  class StyleAnimation extends Animation {
    constructor(target, timing) {
      super(new CSSKeyframeEffect(target, [], timing));
      this.playState = "running";
      this.start = this.timeline.currentTime;
    }

    sync() {
      this.settle();
    }

    started(elapsed) {
      if (this.playState === "paused") return;
      this.start = this.timeline.currentTime - this.effect.timing.delay - elapsed * 1000;
    }
  }

  class CSSAnimation extends StyleAnimation {
    constructor(target, name, timing) {
      super(target, timing);
      this.animationName = name;
    }

    setPlaying(state) {
      const target = this.effect.target;
      const style = getComputedStyle(target);
      const states = CSSDiscovery.values(style.animationPlayState);
      const names = CSSDiscovery.values(style.animationName);
      target.style.animationPlayState = names.map((_, i) => i === this.index ? state : states[i % states.length]).join(", ");
    }

    pause() {
      this.setPlaying("paused");
      super.pause();
    }

    play() {
      this.setPlaying("running");
      super.play();
    }
  }

  class CSSTransition extends StyleAnimation {
    constructor(target, property, timing) {
      super(target, timing);
      this.transitionProperty = property;
      this.effect.properties.add(property);
    }
  }

  class CSSDiscovery {
    static targets = new WeakMap();

    static values(text) {
      return (text.match(/(?:"[^"]*"|'[^']*'|\([^)]*\)|[^,])+/g) ?? []).map(value => value.trim());
    }

    static timing(style, prefix, index) {
      const value = key => {
        const values = CSSDiscovery.values(style[prefix + key]);
        return values[index % values.length];
      };
      const ms = text => (parseFloat(text) || 0) * (text?.endsWith("ms") ? 1 : 1000);
      const timing = { duration: ms(value("Duration")), delay: ms(value("Delay")),
        easing: value("TimingFunction") || "ease", fill: "backwards" };
      if (prefix === "animation") {
        const iterations = value("IterationCount");
        timing.iterations = iterations === "infinite" ? Infinity : Number(iterations ?? 1);
        timing.direction = value("Direction") || "normal";
        timing.fill = value("FillMode") || "none";
      }
      return timing;
    }

    static state(target) {
      if (!this.targets.has(target)) this.targets.set(target, { animations: [], transitions: new Map() });
      return this.targets.get(target);
    }

    static refresh(target, state, started) {
      const style = getComputedStyle(target);
      const previous = [...state.animations];
      const plays = this.values(style.animationPlayState);
      const animations = [];
      const names = this.values(style.animationName);
      for (let index = names.length - 1; index >= 0; index--) {
        const name = names[index].replace(/^["']|["']$/g, "");
        if (names[index] === "none" || /^polymer-(wa|stack)-\d+$/.test(name)) continue;
        const match = previous.findLastIndex(item => item.animationName === name &&
          (started !== name || item.playState !== "finished"));
        if (match < 0 && (started ? started !== name : !ops.op_dom_css_keyframes(target.__id, name).length)) continue;
        const timing = this.timing(style, "animation", index);
        const frameEasing = timing.easing;
        timing.easing = "linear";
        const item = match < 0 ? new CSSAnimation(target, name, timing) : previous.splice(match, 1)[0];
        item.index = index;
        item.effect.frameEasing = frameEasing;
        if (match >= 0) item.effect.updateTiming(timing);
        if (plays[index % plays.length] === "paused" && item.playState === "running") {
          item.hold = item.currentTime;
          item.start = null;
          item.playState = "paused";
        } else if (plays[index % plays.length] === "running" && item.playState === "paused") {
          item.start = item.timeline.currentTime - item.hold;
          item.playState = "running";
        }
        animations.unshift(item);
      }
      state.animations = animations;
      for (const item of previous) if (item.playState !== "finished") item.cancel();
    }

    static transition(type, target, state, init) {
      const property = init.propertyName;
      let item = state.transitions.get(property);
      if (type === "transitionrun" || !item && type === "transitionstart") {
        item?.cancel();
        const style = getComputedStyle(target);
        const index = this.values(style.transitionProperty).findLastIndex(name => name === property || name === "all");
        item = new CSSTransition(target, property, this.timing(style, "transition", Math.max(0, index)));
        state.transitions.set(property, item);
      }
      if (!item) return;
      if (type === "transitionstart") item.started(init.elapsedTime);
      if (type === "transitionend" || type === "transitioncancel") {
        state.transitions.delete(property);
        if (type === "transitionend") item.finish();
        else item.cancel();
      }
    }

    static animation(type, target, state, init) {
      if (type === "animationiteration") return;
      if (type === "animationstart") this.refresh(target, state, init.animationName);
      const matches = state.animations.filter(item => item.animationName === init.animationName);
      const item = type === "animationstart" ? matches.find(item => !item.begun) :
        matches.find(item => item.playState !== "finished" && item.playState !== "idle" &&
          (type !== "animationend" || Math.abs(item.effect.getComputedTiming().activeDuration - init.elapsedTime * 1000) < 1));
      if (!item) return;
      if (type === "animationstart") {
        item.begun = true;
        item.started(init.elapsedTime);
      } else if (type === "animationend") item.finish();
      else if (type === "animationcancel") {
        state.animations.splice(state.animations.indexOf(item), 1);
        item.cancel();
      }
    }

    static event(type, target, init, defer = false) {
      if (!target || /^polymer-(wa|stack)-\d+$/.test(init.animationName)) return;
      const transition = init.propertyName !== undefined;
      if (!init.pseudoElement) {
        const state = this.state(target);
        if (transition) this.transition(type, target, state, init);
        else this.animation(type, target, state, init);
      }
      const Constructor = transition ? TransitionEvent : AnimationEvent;
      const send = () => dispatch(target, new Constructor(type, { ...init, bubbles: true }));
      if (defer) queueMicrotask(send);
      else send();
    }

    static read(target, subtree) {
      const { targets, events } = ops.op_dom_css_discovery(target.__id, subtree);
      for (const [type, id, init] of events) this.event(type, nodeFor(id), init, true);
      return new Set(targets);
    }

    static list(target) {
      const state = this.state(target);
      this.refresh(target, state);
      const transitions = [...state.transitions.values()].sort((a, b) => a.transitionProperty.localeCompare(b.transitionProperty));
      return [...transitions, ...state.animations.filter(item => item.playState !== "idle" &&
        (item.playState !== "finished" || item.effect.getComputedTiming().progress !== null))];
    }
  }
