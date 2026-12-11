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
  const wrappers = new Map();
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

  function serializeDeclarations(declarations) {
    return [...declarations].map(([name, value]) => `${name}: ${value}`).join("; ");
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
      return parseDeclarations(this.element.getAttribute("style")).get(String(name)) || "";
    }

    setProperty(name, value, priority = "") {
      if (value === null || String(value) === "") {
        this.removeProperty(name);
        return;
      }
      const declarations = parseDeclarations(this.element.getAttribute("style"));
      const suffix = String(priority).toLowerCase() === "important" ? " !important" : "";
      declarations.set(String(name), `${String(value)}${suffix}`);
      this.element.setAttribute("style", serializeDeclarations(declarations));
    }

    removeProperty(name) {
      const declarations = parseDeclarations(this.element.getAttribute("style"));
      const previous = declarations.get(String(name)) || "";
      declarations.delete(String(name));
      this.element.setAttribute("style", serializeDeclarations(declarations));
      return previous;
    }

    get cssText() {
      return this.element.getAttribute("style") || "";
    }

    set cssText(value) {
      this.element.setAttribute("style", String(value));
    }

    get length() {
      return parseDeclarations(this.element.getAttribute("style")).size;
    }

    item(index) {
      return [...parseDeclarations(this.element.getAttribute("style")).keys()][index] || "";
    }
  }

