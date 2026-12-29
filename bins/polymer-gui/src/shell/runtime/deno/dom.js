  const HTML_NAMESPACE = "http://www.w3.org/1999/xhtml";
  const PARENT = 0;
  const FIRST_CHILD = 1;
  const LAST_CHILD = 2;
  const NEXT_SIBLING = 3;
  const PREVIOUS_SIBLING = 4;

  function nodeFor(id) {
    if (!id) return null;
    const existing = wrappers.get(id);
    if (existing) return existing;
    const info = ops.op_dom_node_info(id);
    if (!info) return null;
    const node = makeNode(id, info);
    if (!(node instanceof DocumentFragment)) wrappers.set(id, node);
    if (info.parent) Node.link(node, nodeFor(info.parent));
    if (node instanceof HTMLTrackedSurfaceElement) registerPolymerSurface(node, id);
    return node;
  }

  function selectorError(error) {
    return new DOMException(error?.message || String(error), "SyntaxError");
  }

  function query(scope, selector, all) {
    try {
      return ops.op_dom_query(scope.__id, String(selector), all).map(nodeFor).filter(Boolean);
    } catch (error) {
      throw selectorError(error);
    }
  }

  function adoptInto(parent, node) {
    const slot = slotOf(parent.__id);
    if (slotOf(node.__id) === slot) return;
    const moved = ops.op_dom_adopt(node.__id, slot);
    const adopted = [];
    for (let index = 0; index < moved.length; index += 2) {
      const wrapper = wrappers.get(moved[index]);
      wrappers.delete(moved[index]);
      if (wrapper) adopted.push([wrapper, moved[index + 1]]);
    }
    for (const [wrapper, id] of adopted) {
      wrapper.__id = id;
      wrappers.set(id, wrapper);
      if (wrapper instanceof HTMLTrackedSurfaceElement) registerPolymerSurface(wrapper, id);
    }
  }

  function asNode(item) {
    return item instanceof Node ? item : documentNode.createTextNode(String(item));
  }

  class Node extends EventTarget {
    #owner = null;
    #children;

    static link(node, owner) {
      if (node.#owner === owner) return;
      node.#owner?.#children.delete(node);
      node.#owner = owner;
      if (owner) (owner.#children ??= new Set()).add(node);
    }

    constructor(id) {
      super();
      this.__id = id;
      this.__notifiedScroll = [0, 0];
    }

    __relative(relation) {
      return nodeFor(ops.op_dom_relative(this.__id, relation));
    }

    get parentNode() {
      return this.__relative(PARENT);
    }

    get nodeType() {
      return 0;
    }

    dispatchEvent(event) {
      // deno_web's generic EventTarget fast path returns immediately when the
      // target itself has no listener. DOM Nodes are different: an event can
      // still be observed by delegated listeners on any ancestor, Document,
      // or Window. Enter the full DOM dispatcher unconditionally for Nodes.
      return dispatchNativeEvent(this, event);
    }

    get parentElement() {
      const parent = this.parentNode;
      return parent instanceof Element ? parent : null;
    }

    get ownerDocument() {
      return this instanceof Document ? null : documents.get(slotOf(this.__id)) ?? null;
    }

    get childNodes() {
      return ops.op_dom_children(this.__id).map(nodeFor).filter(Boolean);
    }

    get firstChild() {
      return this.__relative(FIRST_CHILD);
    }

    get lastChild() {
      return this.__relative(LAST_CHILD);
    }

    get nextSibling() {
      return this.__relative(NEXT_SIBLING);
    }

    get previousSibling() {
      return this.__relative(PREVIOUS_SIBLING);
    }

    __checkInsertion(child) {
      if (!(child instanceof Node)) throw new TypeError("child must be a Node");
      if (child.contains(this)) {
        throw new DOMException("The new child is an ancestor of the parent", "HierarchyRequestError");
      }
    }

    appendChild(child) {
      this.__checkInsertion(child);
      if (child instanceof DocumentFragment) {
        for (const item of child.childNodes) this.appendChild(item);
        return child;
      }
      adoptInto(this, child);
      ops.op_dom_append_child(this.__id, child.__id);
      Node.link(child, this);
      notifyMutation(this, { type: "childList", addedNodes: [child], removedNodes: [] });
      return child;
    }

    insertBefore(child, before) {
      if (before === null || before === undefined) return this.appendChild(child);
      this.__checkInsertion(child);
      if (!(before instanceof Node)) throw new TypeError("insertBefore expects Nodes");
      if (before.parentNode !== this) {
        throw new DOMException("The reference node is not a child", "NotFoundError");
      }
      if (child instanceof DocumentFragment) {
        for (const item of child.childNodes) this.insertBefore(item, before);
        return child;
      }
      adoptInto(this, child);
      ops.op_dom_insert_before(this.__id, child.__id, before.__id);
      Node.link(child, this);
      notifyMutation(this, { type: "childList", addedNodes: [child], removedNodes: [] });
      return child;
    }

    removeChild(child) {
      if (!(child instanceof Node) || child.parentNode !== this) {
        throw new DOMException("The node is not a child", "NotFoundError");
      }
      ops.op_dom_remove_child(this.__id, child.__id);
      Node.link(child, null);
      notifyMutation(this, { type: "childList", addedNodes: [], removedNodes: [child] });
      return child;
    }

    replaceChildren(...items) {
      const nodes = items.map(asNode).flatMap(node => node instanceof DocumentFragment ? node.childNodes : [node]);
      for (const node of nodes) this.__checkInsertion(node);
      const removed = this.childNodes.filter(child => !nodes.includes(child));
      for (const node of nodes) adoptInto(this, node);
      ops.op_dom_replace_children(this.__id, nodes.map(node => node.__id));
      for (const child of removed) Node.link(child, null);
      for (const child of nodes) Node.link(child, this);
      notifyMutation(this, { type: "childList", addedNodes: nodes, removedNodes: removed });
    }

    replaceChild(child, replaced) {
      this.insertBefore(child, replaced);
      this.removeChild(replaced);
      return replaced;
    }

    remove() {
      this.parentNode?.removeChild(this);
    }

    append(...items) {
      for (const item of items) this.appendChild(asNode(item));
    }

    prepend(...items) {
      const first = this.firstChild;
      for (const item of items) this.insertBefore(asNode(item), first);
    }

    before(...items) {
      const parent = this.parentNode;
      if (!parent) return;
      for (const item of items) parent.insertBefore(asNode(item), this);
    }

    after(...items) {
      const parent = this.parentNode;
      if (!parent) return;
      const reference = this.nextSibling;
      for (const item of items) parent.insertBefore(asNode(item), reference);
    }

    replaceWith(...items) {
      this.before(...items);
      this.remove();
    }

    cloneNode(deep = false) {
      return nodeFor(ops.op_dom_clone(this.__id, Boolean(deep)));
    }

    contains(other) {
      for (let current = other; current instanceof Node; current = current.parentNode) {
        if (current === this) return true;
      }
      return false;
    }

    get isConnected() {
      return this instanceof Document || ops.op_dom_is_connected(this.__id);
    }

    getRootNode() {
      let root = this;
      // Window participates above Document in the event path, but is not a
      // DOM Node and therefore is not the tree root used by the native
      // deno_web dispatch algorithm.
      while (root.parentNode instanceof Node) root = root.parentNode;
      return root;
    }

    get textContent() {
      return ops.op_dom_text_content(this.__id);
    }

    set textContent(value) {
      const text = String(value ?? "");
      this.replaceChildren(...(text ? [documentNode.createTextNode(text)] : []));
    }
  }

  class DocumentFragment extends Node {
    constructor(id = ops.op_dom_create_fragment(0)) {
      super(id);
      wrappers.set(id, this);
    }
    get nodeType() { return 11; }
    get nodeName() { return "#document-fragment"; }
    querySelectorAll(selector) { return query(this, selector, true); }
    querySelector(selector) { return query(this, selector, false)[0] || null; }
  }

  function cssPixel(value) {
    const match = /^\s*(-?(?:\d+\.?\d*|\.\d+))px\s*$/.exec(String(value || ""));
    return match ? Number(match[1]) : null;
  }

  function inlineTranslation(element) {
    const transform = element.style.getPropertyValue("transform");
    const match = /^\s*translate(?:3d)?\(\s*([^,]+),\s*([^,)]+)/.exec(transform);
    return match ? { x: cssPixel(match[1]) || 0, y: cssPixel(match[2]) || 0 } : { x: 0, y: 0 };
  }

  function translatedClientRect(element) {
    let [x, y, width, height] = ops.op_dom_rect(element.__id);
    // Blitz geometry contains layout coordinates. CSS transforms do not alter
    // layout, but browsers include the element's and its ancestors' transforms
    // in getBoundingClientRect(). Keep this calculation synchronous so a drag
    // state machine can write its transform and read the new box in one event.
    for (let current = element; current instanceof Element; current = current.parentElement) {
      const translation = inlineTranslation(current);
      x += translation.x;
      y += translation.y;
    }
    return { x, y, width, height };
  }

  function pointerCaptureTarget(pointerId) {
    const id = Number(pointerId) || 1;
    return pointerCaptures.get(id) || null;
  }

  const ACTIVATED = "a[href], button, input, label, select, summary, textarea";

  const pointerPresses = {
    pressed: new Map(),
    released: new Map(),
    follow(type, pointerId, target) {
      if (type === "pointerdown") {
        this.pressed.set(pointerId, target);
        this.released.delete(pointerId);
      } else if (type === "pointercancel") {
        this.pressed.delete(pointerId);
        this.released.delete(pointerId);
      } else if (type === "pointerup") {
        this.released.set(pointerId, pointerCaptureTarget(pointerId) || this.shared(this.pressed.get(pointerId), target));
        this.pressed.delete(pointerId);
      }
    },
    shared(pressed, target) {
      let current = pressed;
      while (current instanceof Node && !current.contains(target)) current = current.parentNode;
      return current instanceof Node ? current : null;
    },
    click(pointerId, target) {
      const released = this.released.get(pointerId);
      this.released.delete(pointerId);
      return released === undefined ? target : released;
    },
    activates(target, other) {
      const activated = node => node instanceof Element ? node.closest(ACTIVATED) : null;
      return activated(target) === activated(other);
    },
  };

  class Element extends Node {
    animate(keyframes, options) {
      const animation = new Animation(new KeyframeEffect(this, keyframes, options), options?.timeline);
      if (options?.rangeStart != null) animation.rangeStart = options.rangeStart;
      if (options?.rangeEnd != null) animation.rangeEnd = options.rangeEnd;
      animation.id = String(options?.id ?? "");
      animation.play();
      return animation;
    }

    getAnimations(options) {
      return Animation.forTarget(this, options?.subtree, options?.pseudoElement);
    }

    constructor(id, info) {
      super(id);
      this.namespaceURI = info.namespace || HTML_NAMESPACE;
      this.localName = String(info.tag || "");
      this.tagName = this.namespaceURI === HTML_NAMESPACE ? this.localName.toUpperCase() : this.localName;
      this.nodeName = this.tagName;
      this.style = new CSSStyleDeclaration(this);
      this.classList = new DOMTokenList(this, "class");
      this.__capturedPointers = new Set();
    }

    __attributeName(name) {
      name = String(name);
      return this.namespaceURI === HTML_NAMESPACE ? name.toLowerCase() : name;
    }

    get __scroll() {
      return ops.op_dom_scroll_metrics(this.__id);
    }

    get id() {
      return this.getAttribute("id") || "";
    }

    get nodeType() {
      return 1;
    }

    set id(value) {
      this.setAttribute("id", value);
    }

    get className() {
      return this.getAttribute("class") || "";
    }

    set className(value) {
      this.setAttribute("class", value);
    }

    get attributes() {
      return ops.op_dom_attributes(this.__id).map(([name, value]) => ({ name, value }));
    }

    get nextElementSibling() {
      for (let sibling = this.nextSibling; sibling; sibling = sibling.nextSibling) {
        if (sibling instanceof Element) return sibling;
      }
      return null;
    }

    get previousElementSibling() {
      for (let sibling = this.previousSibling; sibling; sibling = sibling.previousSibling) {
        if (sibling instanceof Element) return sibling;
      }
      return null;
    }

    get children() {
      return this.childNodes.filter((node) => node instanceof Element);
    }

    get firstElementChild() {
      return this.children[0] || null;
    }

    get lastElementChild() {
      return this.children.at(-1) || null;
    }

    insertAdjacentElement(position, element) {
      if (!(element instanceof Element)) {
        throw new TypeError("insertAdjacentElement expects an Element");
      }
      switch (String(position).toLowerCase()) {
        case "beforebegin":
          if (!this.parentNode) return null;
          this.parentNode.insertBefore(element, this);
          break;
        case "afterbegin":
          this.insertBefore(element, this.firstChild);
          break;
        case "beforeend":
          this.appendChild(element);
          break;
        case "afterend":
          if (!this.parentNode) return null;
          this.parentNode.insertBefore(element, this.nextSibling);
          break;
        default:
          throw new DOMException(
            `Invalid position '${position}'`,
            "SyntaxError",
          );
      }
      return element;
    }

    get dataset() {
      const element = this;
      return new Proxy({}, {
        get(_, key) {
          if (typeof key !== "string") return undefined;
          return element.getAttribute(`data-${camelToDash(key)}`) ?? undefined;
        },
        set(_, key, value) {
          element.setAttribute(`data-${camelToDash(String(key))}`, String(value));
          return true;
        },
        deleteProperty(_, key) {
          element.removeAttribute(`data-${camelToDash(String(key))}`);
          return true;
        },
        has(_, key) {
          return typeof key === "string" && element.hasAttribute(`data-${camelToDash(key)}`);
        },
        ownKeys() {
          return element.attributes
            .map(({ name }) => name)
            .filter((name) => name.startsWith("data-"))
            .map((name) => dashToCamel(name.slice(5)));
        },
        getOwnPropertyDescriptor(_, key) {
          if (typeof key !== "string") return undefined;
          const value = element.getAttribute(`data-${camelToDash(key)}`);
          if (value === null) return undefined;
          return { value, writable: true, enumerable: true, configurable: true };
        },
      });
    }

    hasAttribute(name) {
      return this.getAttribute(name) !== null;
    }

    getAttribute(name) {
      return ops.op_dom_get_attribute(this.__id, this.__attributeName(name)) ?? null;
    }

    __resetAnimations(name) {
      if (name !== "class" && name !== "style") return;
      EffectStack.targets.get(this)?.resetCSS();
      for (const pseudo of PseudoTarget.targets.get(this)?.values() ?? []) EffectStack.targets.get(pseudo)?.resetCSS();
    }

    setAttribute(name, value) {
      name = this.__attributeName(name);
      this.__resetAnimations(name);
      ops.op_dom_set_attribute(this.__id, name, String(value));
      if (name === "style") EffectStack.targets.get(this)?.render();
      notifyMutation(this, { type: "attributes", attributeName: name });
    }

    getAttributeNS(_namespace, name) {
      return this.getAttribute(name);
    }

    setAttributeNS(_namespace, name, value) {
      this.setAttribute(name, value);
    }

    removeAttribute(name) {
      name = this.__attributeName(name);
      if (!this.hasAttribute(name)) return;
      this.__resetAnimations(name);
      ops.op_dom_remove_attribute(this.__id, name);
      if (name === "style") EffectStack.targets.get(this)?.render();
      notifyMutation(this, { type: "attributes", attributeName: name });
    }

    removeAttributeNS(_namespace, name) {
      this.removeAttribute(name);
    }

    toggleAttribute(name, force) {
      const present = this.hasAttribute(name);
      const next = force === undefined ? !present : Boolean(force);
      if (next && !present) this.setAttribute(name, "");
      if (!next && present) this.removeAttribute(name);
      return next;
    }

    matches(selector) {
      try {
        return ops.op_dom_matches(this.__id, String(selector));
      } catch (error) {
        throw selectorError(error);
      }
    }

    closest(selector) {
      try {
        return nodeFor(ops.op_dom_closest(this.__id, String(selector)));
      } catch (error) {
        throw selectorError(error);
      }
    }

    querySelectorAll(selector) {
      return query(this, selector, true);
    }

    querySelector(selector) {
      return query(this, selector, false)[0] || null;
    }

    getBoundingClientRect() {
      const { x, y, width, height } = translatedClientRect(this);
      return new DOMRect(x, y, width, height);
    }

    getClientRects() {
      return [this.getBoundingClientRect()];
    }

    get offsetParent() {
      return this.parentElement || this.ownerDocument?.body || null;
    }

    get offsetLeft() {
      return ops.op_dom_rect(this.__id)[0];
    }

    get offsetTop() {
      return ops.op_dom_rect(this.__id)[1];
    }

    get offsetWidth() {
      return ops.op_dom_rect(this.__id)[2];
    }

    get offsetHeight() {
      return ops.op_dom_rect(this.__id)[3];
    }

    get clientWidth() {
      return this.__scroll.clientWidth;
    }

    get clientHeight() {
      return this.__scroll.clientHeight;
    }

    get clientLeft() { return this.__scroll.clientLeft; }
    get clientTop() { return this.__scroll.clientTop; }

    get scrollLeft() {
      return this.__scroll.left;
    }
    set scrollLeft(value) { this.scrollTo({ left: value, behavior: "instant" }); }

    get scrollTop() {
      return this.__scroll.top;
    }
    set scrollTop(value) { this.scrollTo({ top: value, behavior: "instant" }); }

    get scrollWidth() { return this.__scroll.width; }
    get scrollHeight() { return this.__scroll.height; }
    scroll(...args) { this.scrollTo(...args); }
    scrollTo(left, top) { this.__requestScroll("to", left, top); }
    scrollBy(left, top) { this.__requestScroll("by", left, top); }
    __requestScroll(kind, left, top) {
      const options = typeof left === "object" ? (left ?? {}) : { left, top };
      const behavior = options.behavior ?? "auto";
      if (!["auto", "instant", "smooth"].includes(behavior)) throw new TypeError("Invalid scroll behavior");
      const number = value => Number.isFinite(Number(value)) ? Number(value) : 0;
      const x = options.left === undefined ? (kind === "by" ? 0 : null) : number(options.left);
      const y = options.top === undefined ? (kind === "by" ? 0 : null) : number(options.top);
      ops.op_dom_scroll(this.__id, { kind, left: x, top: y, behavior });
    }
    scrollIntoView(options = {}) {
      if (typeof options === "boolean") options = { block: options ? "start" : "end" };
      options ??= {};
      const block = options.block ?? "start", inline = options.inline ?? "nearest";
      const alignments = ["start", "center", "end", "nearest"];
      if (!alignments.includes(block) || !alignments.includes(inline)) throw new TypeError("Invalid scroll alignment");
      ops.op_dom_scroll(this.__id, { kind: "intoView", block, inline, nearest: options.container === "nearest" });
    }

    setPointerCapture(pointerId) {
      const id = Number(pointerId);
      this.__capturedPointers.add(id);
      pointerCaptures.set(id, this);
    }
    releasePointerCapture(pointerId) {
      const id = Number(pointerId);
      this.__capturedPointers.delete(id);
      if (pointerCaptures.get(id) === this) pointerCaptures.delete(id);
    }
    hasPointerCapture(pointerId) { return this.__capturedPointers.has(Number(pointerId)); }

    get tabIndex() { return Number(this.getAttribute("tabindex") ?? -1); }
    set tabIndex(value) { this.setAttribute("tabindex", value); }
    get value() { return this.__value ?? (this.getAttribute("value") || ""); }
    set value(value) {
      value = String(value ?? "");
      if (value === this.value) return;
      this.__value = value;
      this.setAttribute("value", value);
    }

    focus(options = {}) {
      const previous = nodeFor(ops.op_dom_focused(slotOf(this.__id)));
      if (previous === this || !ops.op_dom_focus(this.__id)) return;
      if (previous) { dispatch(previous, new Event("blur")); dispatch(previous, new Event("focusout", { bubbles: true })); }
      dispatch(this, new Event("focus")); dispatch(this, new Event("focusin", { bubbles: true }));
      if (!options.preventScroll) this.scrollIntoView({ block: "nearest", inline: "nearest" });
    }

    blur() { if (nodeFor(ops.op_dom_focused(slotOf(this.__id))) === this) this.ownerDocument?.body?.focus(); }

    click() {
      if (this.disabled) return;
      this.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, composed: true }));
    }

    get innerHTML() {
      return this.textContent;
    }

    set innerHTML(value) {
      const removedNodes = this.childNodes;
      if (removedNodes.length) ops.op_dom_replace_children(this.__id, []);
      for (const child of removedNodes) Node.link(child, null);
      ops.op_dom_set_inner_html(this.__id, String(value ?? ""));
      notifyMutation(this, { type: "childList", addedNodes: this.childNodes, removedNodes });
    }
  }

  reflectAttrs(Element, { title: "title", role: "role" }, {
    checked: "checked",
    hidden: "hidden",
    disabled: "disabled",
    readOnly: "readonly",
    required: "required",
  });

  class HTMLElement extends Element {}
  class HTMLImageElement extends HTMLElement {
    attachShader(shader) {
      return attachShader(this, shader);
    }
    get naturalWidth() { return ops.op_dom_image_size(this.__id)[0]; }
    get naturalHeight() { return ops.op_dom_image_size(this.__id)[1]; }
    get complete() { return this.naturalWidth > 0 || !this.getAttribute("src"); }
    __syncImage() {
      const size = ops.op_dom_image_size(this.__id);
      const key = `${this.getAttribute("src")}:${size.join(":")}`;
      if (key === this.__loadedImage) return;
      this.__loadedImage = key;
      if (size[0] > 0 && size[1] > 0) queueMicrotask(() => {
        if (this.__loadedImage === key && this.isConnected) this.dispatchEvent(new Event("load"));
      });
    }
    __failImage() {
      const source = this.getAttribute("src");
      queueMicrotask(() => {
        if (this.getAttribute("src") === source && this.isConnected) this.dispatchEvent(new Event("error"));
      });
    }
  }
  class HTMLHeadElement extends HTMLElement {}
  class HTMLBodyElement extends HTMLElement {}
  class HTMLTemplateElement extends HTMLElement {
    get content() {
      const content = nodeFor(ops.op_dom_template_content(this.__id));
      if (content) Node.link(content, this);
      return content;
    }
    get innerHTML() { return this.content.textContent; }
    set innerHTML(value) {
      const content = this.content;
      content.replaceChildren();
      ops.op_dom_set_inner_html(content.__id, String(value ?? ""));
    }
  }
  class CharacterData extends Node {
    get data() {
      return ops.op_dom_text(this.__id);
    }

    get nodeValue() {
      return this.data;
    }

    set nodeValue(value) {
      this.data = value ?? "";
    }

    get textContent() {
      return this.data;
    }

    set textContent(value) {
      this.data = String(value ?? "");
    }

    get length() {
      return this.data.length;
    }
  }

  class Text extends CharacterData {
    get nodeType() {
      return 3;
    }

    get nodeName() {
      return "#text";
    }

    get data() {
      return super.data;
    }

    set data(value) {
      ops.op_dom_set_text(this.__id, String(value));
      notifyMutation(this, { type: "characterData" });
    }
  }

  class Comment extends CharacterData {
    get nodeType() {
      return 8;
    }

    get nodeName() {
      return "#comment";
    }
  }
