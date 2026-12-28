  class CSSUnitValue {
    constructor(value, unit) {
      this.value = Number(value);
      this.unit = String(unit);
      if (!Number.isFinite(this.value)) throw new TypeError("Invalid CSS value");
    }

    toString() { return this.value + (this.unit === "percent" ? "%" : this.unit); }
  }

  class AnimationTimeline {
    get duration() { return null; }
  }

  class ScrollTimeline extends AnimationTimeline {
    static active = new Set();

    constructor({ source = document.scrollingElement, axis = "block" } = {}) {
      super();
      if (!["x", "y", "block", "inline"].includes(axis)) throw new TypeError("Invalid scroll axis");
      if (source != null && !(source instanceof Element)) throw new TypeError("Invalid scroll source");
      this._source = source;
      this._axis = axis;
    }

    get axis() { return this._axis; }
    get source() { return this._source; }
    get duration() { return CSS.percent(100); }
    get currentTime() {
      const progress = this.progress();
      return progress === null ? null : CSS.percent(progress * 100);
    }

    static update(slot) {
      for (const ref of this.active) {
        const item = ref.deref();
        if (!item) this.active.delete(ref);
        else if (slotOf(item.effect.target.__id) === slot) item.sampleScroll();
      }
    }

    static length(value) {
      const text = String(value).trim();
      const match = /^([-+]?(?:\d+\.?\d*|\.\d+))(px|%|rem|em|vh|vw)?$/i.exec(text);
      if (!match || !match[2] && Number(match[1])) throw new TypeError("Invalid timeline offset");
      return new CSSUnitValue(match[1], match[2] === "%" ? "percent" : match[2] || "px");
    }

    static pixels(length, size, source) {
      const { unit, value } = length;
      switch (unit) {
        case "percent": return size * value / 100;
        case "vh": return innerHeight * value / 100;
        case "vw": return innerWidth * value / 100;
        case "em": return parseFloat(getComputedStyle(source).fontSize) * value;
        case "rem": return parseFloat(getComputedStyle(source.ownerDocument.documentElement).fontSize) * value;
        default: return value;
      }
    }

    static boundary(value, end) {
      if (value == null || value === "normal") return { name: "cover", fraction: end };
      const text = typeof value === "object" && !(value instanceof CSSUnitValue)
        ? [value.rangeName, value.offset].filter(v => v != null).join(" ") : String(value);
      const match = /^(cover|contain|entry|exit|entry-crossing|exit-crossing)(?:\s+(.+))?$/.exec(text.trim());
      const offset = match ? match[2] : text;
      return { name: match?.[1] ?? "cover", fraction: end, offset: offset && this.length(offset) };
    }

    geometry() {
      const source = this.source;
      if (!source?.isConnected) return null;
      const style = getComputedStyle(source);
      const vertical = /^(vertical|sideways)/.test(style.writingMode);
      const x = this.axis === "x" || this.axis === (vertical ? "block" : "inline");
      if (source !== source.ownerDocument.scrollingElement && !/^(auto|scroll|hidden|overlay)$/.test(x ? style.overflowX : style.overflowY)) return null;
      const scroll = source.__scroll;
      const size = x ? scroll.clientWidth : scroll.clientHeight;
      const max = (x ? scroll.width : scroll.height) - size;
      if (!(size > 0 && max > 0)) return null;
      const reverse = x === vertical ? style.writingMode.endsWith("-rl") : style.direction === "rtl";
      const pos = x ? scroll.left : scroll.top;
      return { source, x, size, max, reverse, pos: reverse ? (pos < 0 ? -pos : max - pos) : pos, cover: [0, max] };
    }

    progress(start, end) {
      const geometry = this.geometry();
      if (!geometry) return null;
      const at = (boundary, fallback) => {
        if (!boundary) return geometry.cover[fallback];
        const [a, b] = geometry[boundary.name] ?? geometry.cover;
        return a + (boundary.offset ? ScrollTimeline.pixels(boundary.offset, b - a, geometry.source) : (b - a) * boundary.fraction);
      };
      const a = at(start, 0), b = at(end, 1);
      return a === b ? Number(geometry.pos >= b) : (geometry.pos - a) / (b - a);
    }
  }

  class ViewTimeline extends ScrollTimeline {
    constructor({ subject, axis, inset = "auto" } = {}) {
      super({ source: null, axis });
      if (!(subject instanceof Element)) throw new TypeError("Expected a view timeline subject");
      this._subject = subject;
      const values = typeof inset === "string" ? inset.trim().split(/\s+/) : [...inset];
      if (values.length < 1 || values.length > 2) throw new TypeError("Invalid view timeline inset");
      this.insets = values.map(value => value === "auto" ? null : ScrollTimeline.length(value));
    }

    get subject() { return this._subject; }
    get source() {
      if (!this.subject.isConnected) return null;
      for (let node = this.subject.parentElement; node; node = node.parentElement) {
        const style = getComputedStyle(node);
        if ([style.overflowX, style.overflowY].some(v => /^(auto|scroll|hidden|overlay)$/.test(v))) return node;
      }
      return this.subject.ownerDocument.scrollingElement;
    }
    get startOffset() { const data = this.geometry(); return data && CSS.px(data.cover[0]); }
    get endOffset() { const data = this.geometry(); return data && CSS.px(data.cover[1]); }

    geometry() {
      const data = super.geometry();
      if (!data) return null;
      const { source, x, size, reverse, max } = data;
      const rect = ops.op_dom_view_rect(this.subject.__id, source.__id);
      if (!rect) return null;
      const extent = rect[x ? 2 : 3];
      const offset = rect[x ? 0 : 1] - (x ? source.clientLeft : source.clientTop);
      const position = reverse ? max + size - offset - extent : offset;
      const inset = (index, side) => {
        let length = this.insets[index % this.insets.length];
        if (!length) {
          const padding = getComputedStyle(source)["scrollPadding" + side];
          if (!padding || padding === "auto") return 0;
          length = ScrollTimeline.length(padding);
        }
        return ScrollTimeline.pixels(length, size, source);
      };
      const sides = x ? ["Left", "Right"] : ["Top", "Bottom"];
      if (reverse) sides.reverse();
      const start = position - size + inset(1, sides[1]);
      const end = position + extent - inset(0, sides[0]);
      const a = Math.min(start + extent, end - extent), b = Math.max(start + extent, end - extent);
      return { ...data, cover: [start, end], contain: [a, b], entry: [start, a], exit: [b, end],
        "entry-crossing": [start, start + extent], "exit-crossing": [end - extent, end] };
    }
  }

  class TimelinePlayback extends EventTarget {
    constructor(effect, timeline) {
      super();
      this.effect = effect;
      if (timeline !== null && !(timeline instanceof AnimationTimeline)) throw new TypeError("Invalid animation timeline");
      this._timeline = timeline;
      this._rangeStart = this._rangeEnd = "normal";
    }

    get timeline() { return this._timeline; }
    set timeline(value) {
      if (value === this._timeline) return;
      if (value !== null && !(value instanceof AnimationTimeline)) throw new TypeError("Invalid animation timeline");
      const time = this.localTime;
      const progress = this.endTime ? time / this.endTime : 0;
      this._timeline = value;
      if (this.playState === "idle") return;
      this.hold = time === null ? null : progress * this.endTime;
      this.start = null;
      if (this.playState === "running" && this.rate && value) {
        this.start = this.scrollLinked ? (this.rate < 0 ? this.endTime : 0) : this.clock - this.hold / this.rate;
      }
      this.sync();
    }

    get rangeStart() { return this._rangeStart; }
    set rangeStart(value) {
      this.from = ScrollTimeline.boundary(value, 0);
      this._rangeStart = value;
      if (this.scrollLinked && this.playState !== "idle") this.sync();
    }

    get rangeEnd() { return this._rangeEnd; }
    set rangeEnd(value) {
      this.to = ScrollTimeline.boundary(value, 1);
      this._rangeEnd = value;
      if (this.scrollLinked && this.playState !== "idle") this.sync();
    }

    get scrollLinked() { return this.timeline instanceof ScrollTimeline; }
    get endTime() { return this.effect.timingAt(null).endTime; }
    get clock() {
      if (!this.scrollLinked) return this.timeline?.currentTime ?? null;
      const progress = this.timeline.progress(this.from, this.to);
      return progress === null ? null : progress * this.endTime;
    }

    get localTime() {
      if (this.start === null) return this.hold;
      const clock = this.clock;
      return clock === null ? null : (clock - this.start) * this.rate;
    }

    asTime(value) {
      return this.scrollLinked && value !== null ? CSS.percent(this.endTime ? value * 100 / this.endTime : 0) : value;
    }

    milliseconds(value) {
      if (value instanceof CSSUnitValue && value.unit === "percent" && this.scrollLinked) return value.value * this.endTime / 100;
      if (!Number.isFinite(value) || this.scrollLinked) throw new TypeError("Incompatible timeline time");
      return value;
    }

    get currentTime() { return this.asTime(this.localTime); }
    set currentTime(value) { this.seek(this.milliseconds(value)); }
    get startTime() { return this.asTime(this.start); }
    set startTime(value) {
      if (value === null) return this.pause();
      const time = this.milliseconds(value);
      if (this.playState === "finished") this.renew();
      this.start = time;
      this.playState = "running";
      this.sync();
    }

    seek(time) {
      if (this.playState === "finished") this.renew();
      if (this.playState !== "running") this.playState = "paused";
      this.hold = time;
      const clock = this.playState === "running" && this.rate ? this.clock : null;
      this.start = clock !== null ? clock - time / this.rate : null;
      this.sync();
    }

    sampleScroll() {
      const time = this.localTime;
      if (time === this.sampled) return;
      const timing = this.effect.timingAt(time);
      if (this.native && timing.progress !== null) {
        this.updateScroll(timing);
        ops.op_dom_sample(this.effect.target.__id, this.ticket, timing.progress);
      } else this.sync();
    }

    updateScroll(timing) {
      if (this.scrollRef && (!this.scrollLinked || this.start === null)) ScrollTimeline.active.delete(this.scrollRef);
      if (!this.scrollLinked || this.playState === "idle") return;
      this.sampled = timing.localTime;
      if (this.start !== null) {
        this.scrollRef ??= new WeakRef(this);
        ScrollTimeline.active.add(this.scrollRef);
        const finished = this.sampled !== null && (this.rate < 0 ? this.sampled <= 0 : this.sampled >= timing.endTime);
        if (finished && this.playState !== "finished") {
          this.playState = "finished";
          this.resolve(this);
          this.notify("finish");
        } else if (!finished && this.playState === "finished") {
          this.renew();
          this.playState = "running";
        }
      }
      if (this.sampled !== null) this.settle();
    }
  }
