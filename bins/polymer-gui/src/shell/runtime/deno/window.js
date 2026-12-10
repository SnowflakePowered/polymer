  class Document extends Node {
    get nodeType() {
      return 9;
    }

    get parentNode() {
      return globalThis;
    }

    get nodeName() {
      return "#document";
    }

    get defaultView() {
      return globalThis;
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
      const focused = nodeFor(ops.op_dom_focused());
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
      return nodeFor(ops.op_dom_create_element(tag, namespace));
    }

    createDocumentFragment() { return nodeFor(ops.op_dom_create_fragment()); }

    importNode(node, deep = false) { return node.cloneNode(deep); }

    createTextNode(text) {
      return nodeFor(ops.op_dom_create_text(String(text)));
    }

    createComment(data = "") {
      return nodeFor(ops.op_dom_create_comment(String(data)));
    }

    getElementById(id) {
      return nodeFor(ops.op_dom_element_by_id(String(id)));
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

  function syncLayout(snapshot) {
    dimensions = { width: snapshot.width, height: snapshot.height };
    setDeviceScaleFactor(snapshot.devicePixelRatio);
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
    const resized = snapshot.resized.map((id) => wrappers.get(id)).filter(Boolean);
    if (scrolled.length) queueMicrotask(() => {
      for (const element of scrolled) {
        const target = element === documentNode.documentElement ? documentNode : element;
        dispatch(target, new Event("scroll", { bubbles: target === documentNode }));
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
    getComputedStyle: (element) => new Proxy(Object.freeze({
      getPropertyValue: (name) =>
        ops.op_dom_computed_style(element.__id, String(name)) ?? element.style.getPropertyValue(name),
    }), {
      get: (target, property) => typeof property !== "string" || property in target
        ? Reflect.get(target, property)
        : target.getPropertyValue(camelToDash(property)),
    }),
    postMessage: shellChannel.port2.postMessage.bind(shellChannel.port2),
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
  const shellNavigator = Object.freeze(Object.create(globalThis.navigator, {
    clearImageMipChains: { value: function clearImageMipChains() { ops.op_dom_clear_image_mip_chains(); }, enumerable: true },
    storage: { value: storage, enumerable: true },
  }));
  Object.defineProperty(globalThis, "navigator", { value: shellNavigator, configurable: false });
  Object.defineProperty(globalThis, "CSS", { value: Object.freeze({
    escape(value) { return String(value).replace(/[^a-zA-Z0-9_-]/g, (character) => `\\${character}`); },
  }) });
  const nativeFetch = globalThis.fetch;
  globalThis.fetch = async function fetch(input, init) {
    const url = input instanceof Request ? input.url : String(input);
    if (!/^(theme|library|theme-data):/i.test(url)) return nativeFetch(input, init);
    const resolved = ops.op_shell_resolve_asset(url);
    if (resolved === null) throw new TypeError(`Failed to fetch ${url}`);
    if (!resolved.startsWith("file:")) return nativeFetch(new Request(resolved, new Request(input, init)));
    const asset = await ops.op_shell_read_asset(url);
    const response = new Response(asset.body, { headers: { "content-type": asset.contentType } });
    Object.defineProperty(response, "url", { value: url });
    return response;
  };
  let nextAnimationFrame = 0;
  const animationFrames = new Map();
  globalThis.requestAnimationFrame = (callback) => {
    const id = ++nextAnimationFrame;
    animationFrames.set(id, setTimeout(() => {
      animationFrames.delete(id);
      callback(performance.now());
    }, 16));
    return id;
  };
  globalThis.cancelAnimationFrame = (id) => {
    const timer = animationFrames.get(id);
    if (timer !== undefined) clearTimeout(timer);
    animationFrames.delete(id);
  };

  globalThis.__polymerDom = Object.freeze({
    install(documentId, width, height, scaleFactor) {
      dimensions = { width, height };
      setDeviceScaleFactor(scaleFactor);
      documentNode = nodeFor(documentId);
      globalThis.document = documentNode;
      windowObject.document = documentNode;
    },
    syncLayout() {
      syncLayout(ops.op_dom_take_layout());
      runMicrotasks();
    },
    resize(width, height, scaleFactor) {
      dimensions = { width, height };
      setDeviceScaleFactor(scaleFactor);
      dispatch(windowObject, new Event("resize"));
    },
    dispatchDom(type, targetId, eventClass, init, bubbles, cancelable) {
      let target = nodeFor(targetId) || documentNode;
      if (type === "scroll" && target instanceof Element) {
        target.__notifiedScroll = [init.scrollLeft, init.scrollTop];
        if (target === documentNode.documentElement) {
          target = documentNode;
          bubbles = true;
        }
      }
      if (eventClass === "pointer" || eventClass === "mouse") {
        target = pointerCaptureTarget(init.pointerId) || target;
      }
      if (eventClass === "input" && target instanceof Element) {
        target.__value = init.data;
      }
      if (eventClass === "media" && target instanceof HTMLMediaElement) {
        target.__syncMedia(init);
      }
      const constructors = { mouse: MouseEvent, pointer: PointerEvent, wheel: WheelEvent, keyboard: KeyboardEvent, focus: FocusEvent, input: InputEvent, composition: CompositionEvent };
      const Constructor = constructors[eventClass] || Event;
      const eventInit = { bubbles, cancelable, ...init };
      const event = eventClass === "pointer" ? createPointerEvent(type, eventInit) : new Constructor(type, eventInit);
      dispatch(target, event);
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
