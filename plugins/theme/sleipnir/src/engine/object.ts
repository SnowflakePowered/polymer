import { Cell, Effect } from "./reactive";
import { Color } from "./color";
import type { Context } from "./context";

export type PropertySpec = Readonly<{ type: string; value?: unknown }>;
type Callable = ((...args: unknown[]) => void) & { connect(handler: Function): void; disconnect(handler: Function): void };
type Schema = Readonly<{ properties: ReadonlyMap<string, PropertySpec>; signals: ReadonlyMap<string, readonly string[]>; methods: ReadonlySet<string> }>;
type QObjectClass = Function & Pick<typeof QObject, "properties" | "signals" | "methods" | "enums">;
type AliasTarget = Readonly<{ object: QObject; property?: string }>;

export const BINDING = Symbol("binding");
const DEFAULTS: Readonly<Record<string, unknown>> = { int: 0, real: 0, double: 0, bool: false, string: "", url: "", color: "#000000", list: [] };

export class Signal {
  private handlers: Function[] = [];
  private bound: Callable | null = null;

  constructor(readonly name: string, readonly params: readonly string[]) {}

  connect(handler: Function) {
    this.handlers.push(handler);
  }

  disconnect(handler: Function) {
    this.handlers = this.handlers.filter(item => item !== handler);
  }

  emit(...args: unknown[]) {
    for (const handler of [...this.handlers]) {
      try {
        Cell.untracked(() => handler(...args));
      } catch (error) {
        console.error(`sleipnir: ${this.name} handler failed`, error);
      }
    }
  }

  get connected() {
    return this.handlers.length > 0;
  }

  get callable() {
    if (this.bound) return this.bound;
    const callable = ((...args: unknown[]) => this.emit(...args)) as Callable;
    callable.connect = handler => this.connect(handler);
    callable.disconnect = handler => this.disconnect(handler);
    return this.bound = callable;
  }
}

export class Property extends Cell {
  private color?: Color;
  binding: Effect | null = null;
  source: (() => unknown) | null = null;
  interceptor: ((value: unknown) => void) | null = null;

  constructor(readonly owner: QObject, readonly name: string, readonly type: string, value: unknown) {
    super(value);
  }

  get() {
    const value = this.read();
    if (this.type !== "color") return value;
    if (this.color?.valueOf() !== value) this.color = new Color(String(value));
    return this.color;
  }

  set(value: unknown) {
    if (typeof value === "function" && BINDING in value) return this.bind(value as unknown as () => unknown, "Qt.binding");
    this.unbind();
    this.assign(value);
  }

  assign(value: unknown) {
    const coerced = this.coerce(value);
    if (this.interceptor && this.owner.completed) this.interceptor(coerced);
    else this.store(coerced);
  }

  store(value: unknown) {
    if (this.write(value)) this.owner.changed(this.name);
  }

  bind(evaluate: () => unknown, label: string) {
    this.unbind();
    this.source = evaluate;
    const binding = this.binding = new Effect(() => {
      const value = evaluate();
      Cell.untracked(() => this.assign(value));
    }, label);
    binding.evaluate();
  }

  unbind() {
    this.binding?.dispose();
    this.binding = null;
    this.source = null;
  }

  private coerce(value: unknown) {
    switch (this.type) {
      case "int": return Math.trunc(Number(value ?? 0)) || 0;
      case "real": case "double": return value === undefined ? 0 : Number(value);
      case "bool": return !!value;
      case "string": return value == null ? "" : String(value);
      case "url": return this.owner.qmlContext?.url(value == null ? "" : String(value)) ?? String(value ?? "");
      case "color": return String(value ?? "").trim() || "#000000";
      default: return value;
    }
  }
}

export class QObject {
  static readonly properties: Readonly<Record<string, PropertySpec>> = { objectName: { type: "string" } };
  static readonly signals: Readonly<Record<string, readonly string[]>> = {};
  static readonly methods: readonly string[] = [];
  static readonly enums: Readonly<Record<string, number>> = {};
  private static schemas = new Map<QObjectClass, Schema>();

  #props = new Map<string, Property>();
  #signalMap = new Map<string, Signal>();
  #declared = new Map<string, PropertySpec>();
  #declaredSignals = new Map<string, readonly string[]>();
  #functions = new Set<string>();
  #aliases = new Map<string, () => AliasTarget | null>();
  #owned: QObject[] = [];
  readonly attachments = new Map<string, QObject>();
  qmlContext: Context | null = null;
  defaultProperty: string | null = null;
  completed = false;
  destroyed = false;

  static install(type: QObjectClass) {
    for (const name of Object.keys(type.properties)) {
      if (name in QObject.prototype) continue;
      Object.defineProperty(type.prototype, name, {
        get(this: QObject) { return this.property(name)!.get(); },
        set(this: QObject, value: unknown) { this.property(name)!.set(value); },
        configurable: true,
      });
    }
    for (const name of Object.keys(type.signals)) {
      if (name in type.prototype) continue;
      Object.defineProperty(type.prototype, name, { get(this: QObject) { return this.signal(name)!.callable; }, configurable: true });
    }
  }

  private static schema(type: QObjectClass): Schema {
    let schema = QObject.schemas.get(type);
    if (schema) return schema;
    const parent = type === QObject ? null : QObject.schema(Object.getPrototypeOf(type) as QObjectClass);
    schema = {
      properties: new Map([...parent?.properties ?? [], ...Object.entries(type.properties)]),
      signals: new Map([...parent?.signals ?? [], ...Object.entries(type.signals)]),
      methods: new Set([...parent?.methods ?? [], ...type.methods]),
    };
    QObject.schemas.set(type, schema);
    return schema;
  }

  static enumsOf(type: QObjectClass): Readonly<Record<string, number>> {
    const parent = type === QObject ? {} : QObject.enumsOf(Object.getPrototypeOf(type) as QObjectClass);
    return { ...parent, ...type.enums };
  }

  private get schema() {
    return QObject.schema(this.constructor as QObjectClass);
  }

  spec(name: string) {
    return this.#declared.get(name) ?? this.schema.properties.get(name);
  }

  property(name: string): Property | undefined {
    const alias = this.#aliases.get(name);
    if (alias) {
      const target = alias();
      return target?.property ? target.object.property(target.property) : undefined;
    }
    let property = this.#props.get(name);
    if (property) return property;
    const spec = this.spec(name);
    if (!spec) return undefined;
    const initial = spec.value ?? DEFAULTS[spec.type] ?? (spec.type === "var" || spec.type === "variant" ? undefined : null);
    property = new Property(this, name, spec.type, Array.isArray(initial) ? [...initial] : initial);
    this.#props.set(name, property);
    return property;
  }

  signal(name: string): Signal | undefined {
    const alias = name.endsWith("Changed") ? this.#aliases.get(name.slice(0, -7)) : undefined;
    if (alias) {
      const target = alias();
      return target?.property ? target.object.signal(`${target.property}Changed`) : undefined;
    }
    let signal = this.#signalMap.get(name);
    if (signal) return signal;
    const params = this.#declaredSignals.get(name) ?? this.schema.signals.get(name) ?? (name.endsWith("Changed") && this.spec(name.slice(0, -7)) ? [] : null);
    if (!params) return undefined;
    signal = new Signal(name, params);
    this.#signalMap.set(name, signal);
    return signal;
  }

  propertyNames() {
    return [...this.schema.properties.keys(), ...this.#declared.keys()];
  }

  hasMember(name: string) {
    return this.#declared.has(name) || this.#aliases.has(name) || this.#declaredSignals.has(name) || this.#functions.has(name) || this.schema.properties.has(name) || this.schema.signals.has(name) || this.schema.methods.has(name);
  }

  declare(name: string, spec: PropertySpec) {
    this.#declared.set(name, spec);
    Object.defineProperty(this, name, {
      get: () => this.property(name)!.get(),
      set: (value: unknown) => this.property(name)!.set(value),
      configurable: true,
    });
  }

  aliasTarget(name: string) {
    return this.#aliases.get(name)?.() ?? null;
  }

  declareAlias(name: string, resolve: () => AliasTarget | null) {
    this.#aliases.set(name, resolve);
    Object.defineProperty(this, name, {
      get: () => {
        const target = resolve();
        return target?.property ? target.object.property(target.property)?.get() : target?.object;
      },
      set: (value: unknown) => this.property(name)?.set(value),
      configurable: true,
    });
  }

  declareSignal(name: string, params: readonly string[]) {
    this.#declaredSignals.set(name, params);
    Object.defineProperty(this, name, { get: () => this.signal(name)!.callable, configurable: true });
  }

  declareFunction(name: string, implementation: Function) {
    this.#functions.add(name);
    Object.defineProperty(this, name, { value: implementation, configurable: true, writable: true });
  }

  changed(name: string) {
    this.#signalMap.get(`${name}Changed`)?.emit();
  }

  adopt(child: QObject) {
    this.own(child);
  }

  own(object: QObject) {
    this.#owned.push(object);
  }

  attached<T extends QObject>(name: string, create: () => T): T {
    let attachment = this.attachments.get(name) as T | undefined;
    if (!attachment) {
      attachment = create();
      this.attachments.set(name, attachment);
    }
    return attachment;
  }

  componentComplete() {
    this.completed = true;
  }

  destroy() {
    if (this.destroyed) return;
    this.destroyed = true;
    this.attachments.get("Component")?.signal("destruction")?.emit();
    for (const property of this.#props.values()) property.unbind();
    for (const object of this.#owned) object.destroy();
    for (const attachment of this.attachments.values()) attachment.destroy();
  }
}
QObject.install(QObject);
