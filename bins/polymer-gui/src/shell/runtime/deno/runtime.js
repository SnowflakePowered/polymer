(() => {
  "use strict";

  const { ops, runMicrotasks, webEvents, installFileSystem } = globalThis.__polymerRuntime;
  const registerPolymerSurface = globalThis.__polymerApi.registerSurface;
  const { defineEventHandler } = webEvents;
  const eventDispatch = globalThis.__polymerCreateEventDispatch(webEvents, ops);
  delete globalThis.__polymerCreateEventDispatch;
  const { storage } = installFileSystem(globalThis.__polymerApi.registerFileSystemHandle, { pick: ops.op_fs_pick, storage: ops.op_fs_storage });
  const { MouseEvent, PointerEvent, WheelEvent, KeyboardEvent, FocusEvent, InputEvent, CompositionEvent, createPointerEvent, dispatch, dispatchNativeEvent } = eventDispatch;
  delete globalThis.__polymerRuntime;
  const wrappers = new class extends Map {
    #cleanup = new FinalizationRegistry(({ id, ref }) => {
      if (super.get(id) !== ref) return;
      this.delete(id);
      ops.op_dom_release_detached(id);
    });

    get(id) { return super.get(id)?.deref(); }

    set(id, node) {
      const ref = new WeakRef(node);
      this.#cleanup.register(node, { id, ref });
      return super.set(id, ref);
    }
  }();
  const pointerCaptures = new Map();
  let documentNode = null;
  const documents = new Map();
  const windowProxies = new Map();
  const SLOT_SIZE = 2 ** 26;
  function slotOf(id) {
    return Math.floor(id / SLOT_SIZE) % 64;
  }
  function sendShellMessage(message) {
    ops.op_post_message(message);
  }

  function dashToCamel(value) {
    return value.replace(/-([a-z])/g, (_, letter) => letter.toUpperCase());
  }

  function camelToDash(value) {
    return value.replace(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`);
  }

  function parseDeclarations(value) {
    const declarations = new Map();
    const parts = String(value || "").match(/(?:"[^"]*"|'[^']*'|\((?:"[^"]*"|'[^']*'|[^)"'])*\)|[^;])+/g) ?? [];
    for (const part of parts) {
      const split = part.indexOf(":");
      if (split < 0) continue;
      const name = part.slice(0, split).trim();
      if (name) declarations.set(name, part.slice(split + 1).trim());
    }
    return declarations;
  }

  function reflectAttrs(target, strings, booleans) {
    for (const [property, attribute] of Object.entries(strings)) {
      Object.defineProperty(target.prototype, property, {
        get() { return this.getAttribute(attribute) || ""; },
        set(value) { this.setAttribute(attribute, value); },
        configurable: true,
      });
    }
    for (const [property, attribute] of Object.entries(booleans)) {
      Object.defineProperty(target.prototype, property, {
        get() { return this.hasAttribute(attribute); },
        set(value) { this.toggleAttribute(attribute, Boolean(value)); },
        configurable: true,
      });
    }
  }

  const inlineStyles = new WeakMap();

  function declarationsFor(element) {
    const text = element.getAttribute("style") || "";
    let entry = inlineStyles.get(element);
    if (entry?.text !== text) {
      entry = { text, values: parseDeclarations(text) };
      inlineStyles.set(element, entry);
    }
    return entry;
  }

  class DOMTokenList {
    constructor(element, attribute) {
      this.element = element;
      this.attribute = attribute;
    }

    #tokens() {
      return (this.element.getAttribute(this.attribute) || "").split(/\s+/).filter(Boolean);
    }

    #write(tokens) {
      this.element.setAttribute(this.attribute, [...new Set(tokens)].join(" "));
    }

    contains(token) {
      return this.#tokens().includes(String(token));
    }

    add(...tokens) {
      this.#write([...this.#tokens(), ...tokens.map(String)]);
    }

    remove(...tokens) {
      const removed = new Set(tokens.map(String));
      this.#write(this.#tokens().filter((token) => !removed.has(token)));
    }

    toggle(token, force) {
      token = String(token);
      const present = this.contains(token);
      const next = force === undefined ? !present : Boolean(force);
      if (next && !present) this.add(token);
      if (!next && present) this.remove(token);
      return next;
    }

    replace(oldToken, newToken) {
      const tokens = this.#tokens();
      const index = tokens.indexOf(String(oldToken));
      if (index < 0) return false;
      tokens[index] = String(newToken);
      this.#write(tokens);
      return true;
    }

    get value() {
      return this.element.getAttribute(this.attribute) || "";
    }

    toString() {
      return this.value;
    }

    [Symbol.iterator]() {
      return this.#tokens()[Symbol.iterator]();
    }
  }

  class CSSStyleDeclaration {
    constructor(element) {
      this.element = element;
      return new Proxy(this, {
        get(target, property, receiver) {
          if (typeof property !== "string" || property in target) {
            return Reflect.get(target, property, receiver);
          }
          return target.getPropertyValue(camelToDash(property));
        },
        set(target, property, value, receiver) {
          if (typeof property !== "string" || property in target) {
            return Reflect.set(target, property, value, receiver);
          }
          target.setProperty(camelToDash(property), value);
          return true;
        },
        has(target, property) {
          return Reflect.has(target, property) ||
            (typeof property === "string" &&
              target.getPropertyValue(camelToDash(property)) !== "");
        },
      });
    }

    getPropertyValue(name) {
      return declarationsFor(this.element).values.get(String(name)) || "";
    }

    setProperty(name, value, priority = "") {
      if (value === null || String(value) === "") {
        this.removeProperty(name);
        return;
      }
      const suffix = String(priority).toLowerCase() === "important" ? " !important" : "";
      this.__change(String(name), String(value) + suffix);
    }

    removeProperty(name) {
      return this.__change(String(name), "");
    }

    __change(name, value) {
      const element = this.element;
      const entry = declarationsFor(element);
      const previous = entry.values.get(name) || "";
      if (previous === value) return previous;
      if (name === "animation" || name === "animation-name") EffectStack.targets.get(element)?.resetCSS();
      if (value) entry.values.set(name, value);
      else entry.values.delete(name);
      if (entry.key !== name || !value) {
        entry.key = value ? name : null;
        let text = "", start = 0;
        for (const [key, item] of entry.values) {
          if (text) text += "; ";
          text += key + ": ";
          if (key === name) start = text.length;
          text += item;
        }
        entry.prefix = text.slice(0, start);
        entry.suffix = text.slice(start + value.length);
      }
      entry.text = entry.prefix + value + entry.suffix;
      if (/!\s*important/i.test(previous + value) || /[;{}]/.test(value)) {
        element.setAttribute("style", entry.text);
      } else {
        ops.op_dom_style_property(element.__id, name, value, entry.text);
        const stack = EffectStack.targets.get(element);
        if (stack && (name === "will-change" || name.startsWith("animation") || stack.overrides[name])) stack.render();
        notifyMutation(element, { type: "attributes", attributeName: "style" });
      }
      return previous;
    }

    get cssText() {
      return this.element.getAttribute("style") || "";
    }

    set cssText(value) {
      this.element.setAttribute("style", String(value));
    }

    get length() {
      return declarationsFor(this.element).values.size;
    }

    item(index) {
      return [...declarationsFor(this.element).values.keys()][index] || "";
    }
  }

