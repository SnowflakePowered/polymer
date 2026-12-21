import type { QmlFile } from "./file";
import { QObject } from "./object";
import { Cell } from "./reactive";

type Holder = Record<string, unknown>;

export class Context {
  static readonly roles = new Cell(0);
  readonly ids: Record<string, QObject> = Object.create(null);
  contextObject: QObject | null = null;
  private scopes = new WeakMap<QObject, object>();

  constructor(readonly file: QmlFile, readonly parent: Context | null, readonly model: QObject | null = null) {}

  url(path: string) {
    return this.file.url(path);
  }

  scope(object: QObject) {
    const existing = this.scopes.get(object);
    if (existing) return existing;
    const scope = new Proxy(Object.create(null), new Scope(object, this));
    this.scopes.set(object, scope);
    return scope;
  }

  lookup(name: string, object: QObject): Holder | null {
    for (let context: Context | null = this; context; context = context.parent) {
      if (name in context.ids) return context.ids;
      if (context === this && object.hasMember(name)) return object as unknown as Holder;
      const model = context.model;
      if (model?.hasMember(name)) return model as unknown as Holder;
      const data = model && (model as unknown as { modelData: unknown }).modelData;
      if (data instanceof QObject && data.hasMember(name)) return data as unknown as Holder;
      if (context.contextObject?.hasMember(name)) return context.contextObject as unknown as Holder;
    }
    return null;
  }
}

class Scope implements ProxyHandler<object> {
  private namespaces = new Map<string, unknown>();

  constructor(private object: QObject, private context: Context) {}

  private find(name: string): Holder | null {
    if (/^[A-Z]/.test(name)) {
      let namespace = this.namespaces.get(name);
      if (namespace === undefined && !this.namespaces.has(name)) {
        namespace = this.context.file.namespace(name, this.object);
        this.namespaces.set(name, namespace);
      }
      if (namespace !== undefined) return { [name]: namespace };
    }
    const found = this.context.lookup(name, this.object) ?? this.context.file.engine.global(name);
    if (!found && !(name in globalThis)) Context.roles.read();
    return found;
  }

  has(_target: object, key: string | symbol) {
    return typeof key === "string" && this.find(key) !== null;
  }

  get(_target: object, key: string | symbol) {
    if (typeof key !== "string") return undefined;
    const holder = this.find(key);
    if (!holder) return undefined;
    const value = holder[key];
    if (typeof value !== "function" || !(holder instanceof QObject) || Object.prototype.hasOwnProperty.call(holder, key) || "connect" in value) return value;
    return value.bind(holder);
  }

  set(_target: object, key: string | symbol, value: unknown) {
    if (typeof key !== "string") return false;
    const holder = this.find(key);
    if (!holder || holder === this.context.ids) return false;
    holder[key] = value;
    return true;
  }
}
