  class PseudoTarget {
    static targets = new WeakMap();

    static parse(value) {
      if (value == null) return null;
      const match = /^::?(before|after)$/i.exec(String(value).trim());
      if (!match) throw new DOMException("Expected ::before or ::after", "SyntaxError");
      return "::" + match[1].toLowerCase();
    }

    static for(element, pseudo) {
      if (!this.targets.has(element)) this.targets.set(element, new Map());
      const targets = this.targets.get(element);
      if (!targets.has(pseudo)) targets.set(pseudo, new PseudoTarget(element, pseudo));
      return targets.get(pseudo);
    }

    constructor(element, pseudo) {
      this.element = element;
      this.pseudo = pseudo;
      this.__id = element.__id;
      this.ownerDocument = element.ownerDocument;
      this.style = {};
      this.attribute = "data-polymer-wa-" + ++Animation.serial;
    }

    render(css) {
      if (!css || css === "-") {
        this.rule?.remove();
        this.rule = null;
        this.element.removeAttribute(this.attribute);
        return;
      }
      if (!this.rule) {
        this.element.setAttribute(this.attribute, "");
        this.rule = this.ownerDocument.createElement("style");
        this.ownerDocument.head.appendChild(this.rule);
      }
      this.rule.textContent = "[" + this.attribute + "]" + this.pseudo + "{animation:" + css + " !important}";
    }
  }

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
      if (this.animation.controlled) return super.getKeyframes();
      if (this.transitionFrames) return this.transitionFrames.map(frame => ({ ...frame }));
      const name = this.animation.animationName;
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
    static attached = new Set();

    static prune(slot) {
      for (const item of this.attached) {
        const target = item.effect.target;
        if (slotOf(target.__id) !== slot || target.isConnected) continue;
        if (item instanceof CSSAnimation) Animation.resetCSS(item.effect.subject);
        if (this.attached.has(item)) item.cancel();
      }
    }

    constructor(target, timing) {
      const pseudo = target instanceof PseudoTarget;
      super(new CSSKeyframeEffect(pseudo ? target.element : target, [], { ...timing, pseudoElement: pseudo ? target.pseudo : null }));
      this.playState = "running";
      this.start = this.timeline.currentTime;
    }

    applyStyle(change, timing) {
      this.updating = true;
      try {
        if (change === "timing") this.effect.updateTiming(timing);
        else if (change === "finish") this.finish();
        else this.cancel();
      } finally {
        this.updating = false;
      }
    }

    sync() {
      if (this.updating) return;
      if (!this.controlled) {
        const frames = this.effect.frames.length ? this.effect.frames : this.effect.getKeyframes();
        this.updating = true;
        try {
          this.effect.setKeyframes(frames);
          this.detach(this.effect.subject, CSSDiscovery.state(this.effect.subject));
          this.controlled = true;
        } finally {
          this.updating = false;
        }
      }
      super.sync(true);
      if (animationTargets.get(this.effect.subject)?.has(this)) StyleAnimation.attached.add(this);
      else StyleAnimation.attached.delete(this);
    }

    commitStyles() {
      if (!this.controlled && this.animationName) {
        for (const frame of this.effect.getKeyframes()) for (const key of Object.keys(frame)) {
          if (!["offset", "computedOffset", "easing", "composite"].includes(key)) this.effect.properties.add(camelToDash(key));
        }
      }
      super.commitStyles();
    }

    started(elapsed) {
      if (this.playState === "paused") return;
      this.start = this.timeline.currentTime - this.effect.timing.delay - elapsed * 1000;
    }

    notify(type) {
      super.notify(type);
      if (!this.controlled || type === "remove") return;
      const transition = this.transitionProperty !== undefined;
      const name = (transition ? "transition" : "animation") + (type === "finish" ? "end" : "cancel");
      const Constructor = transition ? TransitionEvent : AnimationEvent;
      const event = new Constructor(name, { bubbles: true, animationName: this.animationName,
        propertyName: this.transitionProperty, pseudoElement: this.effect.pseudoElement ?? "",
        elapsedTime: (type === "finish" ? this.effect.computed().activeDuration : this.cancelTime) / 1000 });
      queueMicrotask(() => dispatch(this.effect.target, event));
    }

    cancel() {
      this.cancelTime = Math.max(0, this.localTime - this.effect.timing.delay);
      super.cancel();
    }
  }

  class CSSAnimation extends StyleAnimation {
    constructor(target, name, timing) {
      super(target, timing);
      this.animationName = name;
    }

    detach(target, state) {
      const style = getComputedStyle(target);
      const names = CSSDiscovery.values(style.animationName);
      const list = ["Duration", "TimingFunction", "Delay", "IterationCount", "Direction", "FillMode", "PlayState"]
        .map(key => CSSDiscovery.values(style["animation" + key]));
      const remaining = names.map((name, i) => {
        if (i === this.index || name === "none" || CSSDiscovery.internal.test(name)) return "";
        return [...list.map(values => values[i % values.length]), name].join(" ");
      }).filter(Boolean);
      state.animations = state.animations.filter(item => item !== this);
      if (this.playState !== "finished" || this.begun) state.suppressed.add(this.animationName);
      Animation.ownedCSS.set(target, remaining.join(", "));
      if (!animationTargets.has(target)) animationTargets.set(target, new Set());
    }
  }

  class CSSTransition extends StyleAnimation {
    constructor(target, property, timing) {
      super(target, timing);
      this.transitionProperty = property;
      const from = getComputedStyle(target).getPropertyValue(property);
      const to = ops.op_dom_computed_style(target.__id, property, this.effect.pseudoElement ?? "", true);
      this.effect.transitionFrames = [from, to].map((value, offset) => ({
        offset, computedOffset: offset, easing: "linear", composite: "auto", [dashToCamel(property)]: value,
      }));
      this.effect.properties.add(property);
    }

    detach(target, state) {
      const property = this.transitionProperty;
      if (state.transitions.get(property) !== this) return;
      state.transitions.delete(property);
      state.suppressed.add(property);
      this.blockTransition(target, state);
      CSSDiscovery.read(this.effect.target, false);
      if (this.effect.frames.length === 2) {
        const key = dashToCamel(property);
        this.effect.frames[1][key] = getComputedStyle(target).getPropertyValue(property);
        this.effect.setKeyframes(this.effect.frames);
      }
    }

    blockTransition(target, state) {
      const host = this.effect.target;
      this.attribute = "data-polymer-transition-" + ++Animation.serial;
      const properties = CSSDiscovery.values(getComputedStyle(target).transitionProperty)
        .flatMap(name => name === "all" ? [...state.transitions.keys()] :
          name === this.transitionProperty ? ["--polymer-inactive"] : [name]);
      host.setAttribute(this.attribute, "");
      this.blocker = Animation.installRule(host.ownerDocument, "[" + this.attribute + "]" + (this.effect.pseudoElement ?? "") +
        "{transition-property:" + (properties.join(", ") || "none") + " !important}");
    }

    sync() {
      if (this.updating) return;
      const active = this.playState === "running" || this.playState === "paused";
      if (active && this.controlled && !this.blocker) {
        this.blockTransition(this.effect.subject, CSSDiscovery.state(this.effect.subject));
      }
      const rule = this.rule;
      super.sync();
      if (!active && this.blocker) {
        CSSDiscovery.read(this.effect.target, false);
        if (rule && !this.rule) {
          rule.remove();
          CSSDiscovery.read(this.effect.target, false);
        }
        this.blocker.remove();
        this.blocker = null;
        this.effect.target.removeAttribute(this.attribute);
      }
    }
  }

  class CSSDiscovery {
    static internal = /^polymer-(wa|stack)-\d+$/;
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
      if (!this.targets.has(target)) this.targets.set(target, { animations: [], transitions: new Map(), suppressed: new Set() });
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
        if (names[index] === "none" || this.internal.test(name)) continue;
        const match = previous.findLastIndex(item => item.animationName === name &&
          (started !== name || item.playState !== "finished"));
        if (match < 0 && (started ? started !== name : !ops.op_dom_css_keyframes(target.__id, name).length)) continue;
        const timing = this.timing(style, "animation", index);
        const frameEasing = timing.easing;
        timing.easing = "linear";
        const item = match < 0 ? new CSSAnimation(target, name, timing) : previous.splice(match, 1)[0];
        item.index = index;
        item.effect.frameEasing = frameEasing;
        if (match >= 0) item.applyStyle("timing", timing);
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
      for (const item of previous) if (item.playState !== "finished") item.applyStyle("cancel");
    }

    static transition(type, target, state, init) {
      const property = init.propertyName;
      let item = state.transitions.get(property);
      if (type === "transitionrun" || !item && type === "transitionstart") {
        item?.applyStyle("cancel");
        const style = getComputedStyle(target);
        const index = this.values(style.transitionProperty).findLastIndex(name => name === property || name === "all");
        item = new CSSTransition(target, property, this.timing(style, "transition", Math.max(0, index)));
        state.transitions.set(property, item);
      }
      if (!item) return;
      if (type === "transitionstart") item.started(init.elapsedTime);
      if (type === "transitionend" || type === "transitioncancel") {
        state.transitions.delete(property);
        if (type === "transitionend") item.applyStyle("finish");
        else item.applyStyle("cancel");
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
      } else if (type === "animationend") item.applyStyle("finish");
      else if (type === "animationcancel") {
        state.animations.splice(state.animations.indexOf(item), 1);
        item.applyStyle("cancel");
      }
    }

    static event(type, target, init, defer = false) {
      if (!target || this.internal.test(init.animationName)) return;
      const transition = init.propertyName !== undefined;
      const subject = init.pseudoElement ? PseudoTarget.for(target, init.pseudoElement) : target;
      const state = this.state(subject);
      const key = init.propertyName ?? init.animationName;
      if (type.endsWith("cancel") && state.suppressed.delete(key)) return;
      if (type.endsWith("start") || type === "transitionrun") state.suppressed.delete(key);
      if (transition) this.transition(type, subject, state, init);
      else this.animation(type, subject, state, init);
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
