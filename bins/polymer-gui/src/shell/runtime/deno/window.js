  class Document extends Node {
    get timeline() { return documentTimeline; }
    getAnimations() { return Animation.forTarget(this, true); }

    get nodeType() {
      return 9;
    }

    get parentNode() {
      return this.defaultView;
    }

    get __slot() {
      return slotOf(this.__id);
    }

    get nodeName() {
      return "#document";
    }

    get defaultView() {
      return this.__slot ? windowProxies.get(this.__slot) ?? null : globalThis;
    }

    get textContent() {
      return null;
    }

    get scrollingElement() { return this.documentElement; }

    get documentElement() {
      return this.childNodes.find((node) => node instanceof Element && node.localName === "html") || null;
    }

    get head() {
      return this.documentElement?.querySelector("head") || null;
    }

    get body() {
      return this.documentElement?.querySelector("body") || null;
    }

    get readyState() {
      return "complete";
    }

    get activeElement() {
      const focused = nodeFor(ops.op_dom_focused(this.__slot));
      return focused && focused !== this.documentElement ? focused : this.body;
    }

    get visibilityState() {
      return "visible";
    }

    get hidden() {
      return false;
    }

    createElement(tag) {
      return this.createElementNS(HTML_NAMESPACE, tag);
    }

    createElementNS(namespace, tag) {
      namespace = namespace || HTML_NAMESPACE;
      tag = namespace === HTML_NAMESPACE ? String(tag).toLowerCase() : String(tag);
      return nodeFor(ops.op_dom_create_element(tag, namespace, this.__slot));
    }

    createDocumentFragment() { return nodeFor(ops.op_dom_create_fragment(this.__slot)); }

    importNode(node, deep = false) { return node.cloneNode(deep); }

    createTextNode(text) {
      return nodeFor(ops.op_dom_create_text(String(text), this.__slot));
    }

    createComment(data = "") {
      return nodeFor(ops.op_dom_create_comment(String(data), this.__slot));
    }

    elementFromPoint(x, y) {
      return nodeFor(ops.op_dom_element_from_point(this.__slot, Number(x), Number(y)));
    }

    getElementById(id) {
      return nodeFor(ops.op_dom_element_by_id(String(id), this.__slot));
    }

    querySelectorAll(selector) {
      return query(this, selector, true);
    }

    querySelector(selector) {
      return query(this, selector, false)[0] || null;
    }

    getElementsByTagName(tag) {
      return this.querySelectorAll(String(tag));
    }
  }

  function makeNode(id, info) {
    switch (info.kind) {
      case "document": return new Document(id);
      case "text": return new Text(id);
      case "comment": return new Comment(id);
      case "fragment": return new DocumentFragment(id);
    }
    switch (info.tag) {
      case "tracked-surface": return new HTMLTrackedSurfaceElement(id, info);
      case "tracked-surface-group": return new HTMLTrackedSurfaceGroupElement(id, info);
      case "template": return new HTMLTemplateElement(id, info);
      case "img": return new HTMLImageElement(id, info);
      case "audio": return new HTMLAudioElement(id, info);
      case "video": return new HTMLVideoElement(id, info);
      case "head": return new HTMLHeadElement(id, info);
      case "body": return new HTMLBodyElement(id, info);
      default: return new HTMLElement(id, info);
    }
  }

  for (const type of ["mousedown", "mouseup", "mousemove", "click", "keydown", "keyup", "scroll"]) {
    defineEventHandler(Element.prototype, type);
    defineEventHandler(Document.prototype, type);
    defineEventHandler(globalThis, type);
  }
  defineEventHandler(globalThis, "message");

  let dimensions = { width: 0, height: 0 };
  let deviceScaleFactor = 1;
  const windowObject = globalThis;

  function setDeviceScaleFactor(value) {
    deviceScaleFactor = Number.isFinite(value) && value > 0 ? value : 1;
  }

  const resized = new Set();

  function setView(slot, width, height, scaleFactor) {
    const proxy = windowProxies.get(slot);
    if (proxy) {
      proxy.__view = { width, height, scale: Number.isFinite(scaleFactor) && scaleFactor > 0 ? scaleFactor : 1 };
      return proxy;
    }
    if (slot) return null;
    dimensions = { width, height };
    setDeviceScaleFactor(scaleFactor);
    return windowObject;
  }

  class WindowProxy extends EventTarget {
    constructor(slot, width, height) {
      super();
      this.__slot = slot;
      this.__view = { width, height, scale: deviceScaleFactor };
      this.__closed = false;
    }

    get window() { return this; }
    get self() { return this; }
    get document() { return documents.get(this.__slot) ?? null; }
    get opener() { return windowObject; }
    get closed() { return this.__closed; }
    get innerWidth() { return this.__view.width; }
    get innerHeight() { return this.__view.height; }
    get devicePixelRatio() { return this.__view.scale; }

    close() {
      if (this.__closed) return;
      ops.op_window_close(this.__slot);
      closeWindow(this.__slot);
    }

    focus() {
      if (!this.__closed) ops.op_window_focus(this.__slot);
    }

    minimize() {
      if (!this.__closed) ops.op_window_command(this.__slot, "minimize");
    }

    toggleMaximize() {
      if (!this.__closed) ops.op_window_command(this.__slot, "toggle-maximize");
    }

    startDragging() {
      if (!this.__closed) ops.op_window_command(this.__slot, "drag");
    }

    postMessage(message) {
      const data = structuredClone(message);
      setTimeout(() => this.dispatchEvent(new MessageEvent("message", { data, source: windowObject })), 0);
    }

    getComputedStyle(element, pseudo) { return windowObject.getComputedStyle(element, pseudo); }
    requestAnimationFrame(callback) { return windowObject.requestAnimationFrame(callback); }
    cancelAnimationFrame(id) { windowObject.cancelAnimationFrame(id); }
  }
  defineEventHandler(WindowProxy.prototype, "message");

  function closeWindow(slot) {
    const proxy = windowProxies.get(slot);
    if (!proxy || proxy.__closed) return;
    proxy.__closed = true;
    documents.delete(slot);
    windowProxies.delete(slot);
    for (const id of [...wrappers.keys()]) {
      if (slotOf(id) === slot) wrappers.delete(id);
    }
    dispatch(proxy, new Event("pagehide"));
    dispatch(proxy, new Event("unload"));
  }

  function syncLayout(snapshot) {
    setView(snapshot.slot, snapshot.width, snapshot.height, snapshot.devicePixelRatio);
    if (StyleAnimation.attached.size) StyleAnimation.prune(snapshot.slot);
    if (ScrollTimeline.active.size) ScrollTimeline.update(snapshot.slot);
    const scrolled = [];
    for (const id of snapshot.scrolled) {
      const node = wrappers.get(id);
      if (!(node instanceof Element)) continue;
      const { left, top } = node.__scroll;
      if (node.__notifiedScroll[0] === left && node.__notifiedScroll[1] === top) continue;
      node.__notifiedScroll = [left, top];
      scrolled.push(node);
    }
    for (const id of snapshot.images) {
      const node = wrappers.get(id);
      if (node instanceof HTMLImageElement) node.__syncImage();
    }
    for (const id of snapshot.failedImages) {
      const node = wrappers.get(id);
      if (node instanceof HTMLImageElement) node.__failImage();
    }
    const resized = snapshot.resized.map((id) => wrappers.get(id)).filter(Boolean);
    if (scrolled.length) queueMicrotask(() => {
      for (const element of scrolled) {
        const owner = element.ownerDocument;
        const target = element === owner?.documentElement ? owner : element;
        dispatch(target, new Event("scroll", { bubbles: target === owner }));
      }
    });
    if (resized.length) queueMicrotask(() => {
      for (const observer of resizeObservers) {
        const entries = resized.filter((target) => observer.targets.has(target)).map((target) => ({
          target,
          contentRect: target.getBoundingClientRect(),
          borderBoxSize: [{ inlineSize: target.offsetWidth, blockSize: target.offsetHeight }],
          contentBoxSize: [{ inlineSize: target.clientWidth, blockSize: target.clientHeight }],
        }));
        if (entries.length) observer.callback(entries, observer);
      }
    });
  }

  const shellChannel = new MessageChannel();
  shellChannel.port1.addEventListener("message", (event) => {
    sendShellMessage(event.data);
  });
  shellChannel.port1.start();

  Object.assign(globalThis, {
    // MainWorker exposes the web platform on globalThis, but unlike a browser
    // it does not install the Window aliases expected by browser-targeted
    // modules emitted by browser-targeted Vite builds.
    window: windowObject,
    self: windowObject,
    parent: windowObject,
    top: windowObject,
    MouseEvent,
    WheelEvent,
    KeyboardEvent,
    Animation,
    AnimationPlaybackEvent,
    CSSAnimation,
    CSSTransition,
    AnimationEvent,
    TransitionEvent,
    KeyframeEffect,
    AnimationTimeline,
    DocumentTimeline,
    ScrollTimeline,
    ViewTimeline,
    CSSUnitValue,
    Node,
    Text,
    Comment,
    Element,
    HTMLElement,
    HTMLImageElement,
    HTMLMediaElement,
    HTMLAudioElement,
    HTMLVideoElement,
    Audio,
    HTMLHeadElement,
    HTMLBodyElement,
    HTMLDivElement: HTMLElement,
    HTMLIFrameElement: HTMLElement,
    HTMLInputElement: HTMLElement,
    HTMLSelectElement: HTMLElement,
    HTMLTextAreaElement: HTMLElement,
    SVGElement: HTMLElement,
    MutationObserver,
    ResizeObserver,
    IntersectionObserver,
    PointerEvent,
    FocusEvent,
    InputEvent,
    CompositionEvent,
    DocumentFragment,
    HTMLTemplateElement,
    HTMLTrackedSurfaceElement,
    HTMLTrackedSurfaceGroupElement,
    ShaderPreset,
    FilterChain,
    Document,
    document: null,
    scroll(...args) { documentNode.documentElement?.scrollTo(...args); },
    scrollTo(...args) { documentNode.documentElement?.scrollTo(...args); },
    scrollBy(...args) { documentNode.documentElement?.scrollBy(...args); },
    getComputedStyle: (element, pseudo = "") => new Proxy(Object.freeze({
      getPropertyValue: (name) =>
        ops.op_dom_computed_style(element.__id, String(name), pseudo || element.pseudo || "", false) ??
            (pseudo || element.pseudo ? "" : element.style.getPropertyValue(name)),
    }), {
      get: (target, property) => typeof property !== "string" || property in target
        ? Reflect.get(target, property)
        : target.getPropertyValue(camelToDash(property)),
    }),
    postMessage: shellChannel.port2.postMessage.bind(shellChannel.port2),
    opener: null,
    closed: false,
    open(url = "", target = "_blank", features = "") {
      if (url !== "" && String(url) !== "about:blank") {
        throw new DOMException("Polymer opens only blank windows", "NotSupportedError");
      }
      const options = Object.fromEntries(String(features).split(",")
        .map((feature) => feature.split("=").map((part) => part.trim().toLowerCase()))
        .filter(([name]) => name));
      const width = Math.max(1, Math.round(Number(options.width) || 1024));
      const height = Math.max(1, Math.round(Number(options.height) || 768));
      const titlebar = !["no", "0", "false"].includes(options.titlebar);
      const name = target && !String(target).startsWith("_") ? String(target) : "";
      const id = ops.op_window_open(name, width, height, titlebar);
      if (!id) return null;
      const slot = slotOf(id);
      const proxy = new WindowProxy(slot, width, height);
      windowProxies.set(slot, proxy);
      documents.set(slot, nodeFor(id));
      return proxy;
    },
  });
  Object.defineProperties(globalThis, {
    innerWidth: { get: () => dimensions.width },
    innerHeight: { get: () => dimensions.height },
    devicePixelRatio: { get: () => deviceScaleFactor },
    scrollX: { get: () => documentNode?.documentElement?.scrollLeft ?? 0 },
    scrollY: { get: () => documentNode?.documentElement?.scrollTop ?? 0 },
    pageXOffset: { get: () => documentNode?.documentElement?.scrollLeft ?? 0 },
    pageYOffset: { get: () => documentNode?.documentElement?.scrollTop ?? 0 },
  });
  const shellLocation = Object.create(globalThis.location, {
    reload: { value: function reload() { ops.op_shell_reload(); }, enumerable: true },
  });
  Object.defineProperty(globalThis, "location", {
    ...Object.getOwnPropertyDescriptor(globalThis, "location"),
    get: () => shellLocation,
    configurable: false,
  });
  let activated = false;
  const activateFromController = (event) => {
    const pad = Polymer.input.get(event.detail.index);
    if (pad && (pad.buttons || pad.leftStick.some(axis => Math.abs(axis) >= 12000)
        || pad.rightStick.some(axis => Math.abs(axis) >= 12000))) {
      activated = true;
      Polymer.input.removeEventListener("input", activateFromController);
    }
  };
  Polymer.input.addEventListener("input", activateFromController);
  function vibrate(pattern) {
    if (!arguments.length) throw new TypeError("vibrate requires a pattern");
    const timings = [];
    if (pattern != null && typeof pattern === "object" && pattern[Symbol.iterator] != null) {
      for (const duration of pattern) {
        timings.push(Math.min(duration >>> 0, 10000));
        if (timings.length === 10) break;
      }
      if (timings.length % 2 === 0) timings.pop();
    } else {
      timings.push(Math.min(pattern >>> 0, 10000));
    }
    return activated && ops.op_navigator_vibrate(timings);
  }
  const shellNavigator = Object.freeze(Object.create(globalThis.navigator, {
    vibrate: { value: vibrate, enumerable: true },
    clearImageMipChains: { value: function clearImageMipChains() { ops.op_dom_clear_image_mip_chains(); }, enumerable: true },
    storage: { value: storage, enumerable: true },
  }));
  Object.defineProperty(globalThis, "navigator", { value: shellNavigator, configurable: false });
  Object.defineProperty(globalThis, "CSS", { value: Object.freeze({
    percent: value => new CSSUnitValue(value, "percent"),
    px: value => new CSSUnitValue(value, "px"),
    escape(value) { return String(value).replace(/[^a-zA-Z0-9_-]/g, (character) => `\\${character}`); },
  }) });
  const nativeFetch = globalThis.fetch;
  globalThis.fetch = async function fetch(input, init) {
    const url = input instanceof Request ? input.url : String(input);
    if (!/^(theme|library|theme-data):/i.test(url)) return nativeFetch(input, init);
    const resolved = ops.op_shell_resolve_asset(url);
    if (resolved === null) throw new TypeError(`Failed to fetch ${url}`);
    if (!resolved.startsWith("file:") && !resolved.startsWith("theme:")) return nativeFetch(new Request(resolved, new Request(input, init)));
    const asset = await ops.op_shell_read_asset(url);
    const response = new Response(asset.body, { headers: { "content-type": asset.contentType } });
    Object.defineProperty(response, "url", { value: url });
    return response;
  };
  let nextAnimationFrame = 0;
  let animationFrameTimer = null;
  let animationFrameTime = 0;
  const animationFrameInterval = 1000 / 60;
  const animationFrames = new Map();
  const runAnimationFrames = () => {
    animationFrameTimer = null;
    const now = performance.now();
    animationFrameTime += Math.max(1, Math.floor((now - animationFrameTime) / animationFrameInterval) + 1) * animationFrameInterval;
    for (const id of [...animationFrames.keys()]) {
      const callback = animationFrames.get(id);
      if (!callback) continue;
      animationFrames.delete(id);
      try { callback(now); } catch (error) { reportError(error); }
    }
  };
  globalThis.requestAnimationFrame = (callback) => {
    if (typeof callback !== "function") throw new TypeError("Animation frame callback must be a function");
    const id = ++nextAnimationFrame;
    animationFrames.set(id, callback);
    if (animationFrameTimer === null) {
      const now = performance.now();
      animationFrameTime = Math.max(animationFrameTime, now);
      animationFrameTimer = setTimeout(runAnimationFrames, animationFrameTime - now);
    }
    return id;
  };
  globalThis.cancelAnimationFrame = (id) => {
    animationFrames.delete(id);
    if (!animationFrames.size && animationFrameTimer !== null) {
      clearTimeout(animationFrameTimer);
      animationFrameTimer = null;
    }
  };

  globalThis.__polymerDom = Object.freeze({
    animations(events) {
      Animation.dispatch(events);
      runMicrotasks();
    },
    install(documentId, width, height, scaleFactor) {
      dimensions = { width, height };
      setDeviceScaleFactor(scaleFactor);
      documentNode = nodeFor(documentId);
      documents.set(0, documentNode);
      globalThis.document = documentNode;
      windowObject.document = documentNode;
    },
    syncLayout() {
      for (const snapshot of ops.op_dom_take_layout()) syncLayout(snapshot);
      for (const view of resized) {
        const focused = view.document?.activeElement;
        if (focused && (focused.tagName === "INPUT" || focused.tagName === "TEXTAREA" || focused.isContentEditable)) {
          focused.scrollIntoView({ block: "nearest", inline: "nearest" });
        }
      }
      resized.clear();
      runMicrotasks();
    },
    /** Like a browser, keeps the focused text field in view once the resized window is laid out again. */
    resize(slot, width, height, scaleFactor) {
      const view = setView(slot, width, height, scaleFactor);
      if (!view) return;
      resized.add(view);
      dispatch(view, new Event("resize"));
    },
    closed(slot) {
      closeWindow(slot);
      runMicrotasks();
    },
    dispatchDom(type, targetId, eventClass, init, bubbles, cancelable) {
      let target = eventClass === "window"
        ? (targetId ? windowProxies.get(targetId) : globalThis)
        : nodeFor(targetId) || documentNode;
      if (!activated && (type === "keydown" || type === "mousedown" || type === "pointerdown" || type === "pointerup")) {
        activated = true;
        Polymer.input.removeEventListener("input", activateFromController);
      }
      if (init.animationName != null || init.propertyName != null) {
        CSSDiscovery.event(type, target, init);
        runMicrotasks();
        return;
      }
      if (type === "scroll" && target instanceof Element) {
        target.__notifiedScroll = [init.scrollLeft, init.scrollTop];
        if (target === target.ownerDocument?.documentElement) {
          target = target.ownerDocument;
          bubbles = true;
        }
      }
      if (eventClass === "pointer" || eventClass === "mouse") {
        target = pointerCaptureTarget(init.pointerId) || target;
        pointerPresses.follow(type, init.pointerId, target);
      }
      if (eventClass === "keyboard") pointerPresses.released.clear();
      const hit = target;
      if (type === "click") target = pointerPresses.click(init.pointerId, target);
      if (!target) return ops.op_event_result(false, true, true);
      if (eventClass === "input" && target instanceof Element) {
        target.__value = init.data;
      }
      if (eventClass === "media" && target instanceof HTMLMediaElement) {
        target.__syncMedia(init);
      }
      const constructors = { window: FocusEvent, mouse: MouseEvent, pointer: PointerEvent, wheel: WheelEvent, keyboard: KeyboardEvent, focus: FocusEvent, input: InputEvent, composition: CompositionEvent };
      const Constructor = constructors[eventClass] || Event;
      const eventInit = { bubbles, cancelable, ...init };
      const event = eventClass === "pointer" ? createPointerEvent(type, eventInit) : new Constructor(type, eventInit);
      dispatch(target, event);
      if (type === "click" && !pointerPresses.activates(target, hit)) ops.op_event_result(true, true, true);
      if (eventClass === "media" && target instanceof HTMLMediaElement) target.__settle(type);
      // Proc the microtask queue before propagating DOM effects.
      runMicrotasks();
      const pressed = type === "mousedown" && !Number(init.button) && !event.defaultPrevented && target instanceof Element
        ? target.closest("button, a[href], [tabindex], input, select, textarea, label") : null;
      if (pressed && !pressed.hasAttribute("disabled") && (["BUTTON", "A"].includes(pressed.tagName) || Number(pressed.getAttribute("tabindex")) >= 0)
        && !["INPUT", "SELECT", "TEXTAREA", "LABEL"].includes(pressed.tagName)) pressed.focus({ preventScroll: true });
      if (eventClass === "pointer" && (type === "pointerup" || type === "pointercancel")) {
        const pointerId = Number(init.pointerId) || 1;
        target.__capturedPointers?.delete(pointerId);
        if (pointerCaptures.get(pointerId) === target) pointerCaptures.delete(pointerId);
      }
    },
  });
})();
