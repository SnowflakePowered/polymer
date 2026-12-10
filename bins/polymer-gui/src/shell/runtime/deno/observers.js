  const mutationObservers = new Set();
  function notifyMutation(target, record) {
    for (const observer of mutationObservers) observer.__enqueue({ target, ...record });
  }
  class MutationObserver {
    constructor(callback) { this.callback = callback; this.records = []; this.targets = new Map(); this.queued = false; }
    observe(target, options = {}) { this.targets.set(target, options); mutationObservers.add(this); }
    disconnect() { this.targets.clear(); this.records.length = 0; mutationObservers.delete(this); }
    takeRecords() { return this.records.splice(0); }
    __enqueue(record) {
      const interested = [...this.targets].some(([target, options]) => record.target === target || (options.subtree && target.contains(record.target)));
      if (!interested) return;
      this.records.push(record);
      if (this.queued) return;
      this.queued = true;
      queueMicrotask(() => { this.queued = false; const records = this.takeRecords(); if (records.length) this.callback(records, this); });
    }
  }
  const resizeObservers = new Set();
  class ResizeObserver {
    constructor(callback) { this.callback = callback; this.targets = new Set(); }
    observe(target) { this.targets.add(target); resizeObservers.add(this); }
    unobserve(target) { this.targets.delete(target); if (!this.targets.size) resizeObservers.delete(this); }
    disconnect() { this.targets.clear(); resizeObservers.delete(this); }
  }
  class IntersectionObserver {
    constructor(callback, options = {}) {
      this.callback = callback;
      this.root = options.root || null;
      this.rootMargin = options.rootMargin || "0px";
      this.thresholds = Array.isArray(options.threshold)
        ? options.threshold
        : [options.threshold ?? 0];
      this.targets = new Set();
    }
    observe(target) {
      this.targets.add(target);
      queueMicrotask(() => {
        if (!this.targets.has(target)) return;
        const rect = target.getBoundingClientRect();
        const visible = target.isConnected && rect.width > 0 && rect.height > 0;
        this.callback([{
          time: performance.now(),
          target,
          rootBounds: null,
          boundingClientRect: rect,
          intersectionRect: visible ? rect : new DOMRectReadOnly(),
          isIntersecting: visible,
          intersectionRatio: visible ? 1 : 0,
        }], this);
      });
    }
    unobserve(target) { this.targets.delete(target); }
    disconnect() { this.targets.clear(); }
    takeRecords() { return []; }
  }

