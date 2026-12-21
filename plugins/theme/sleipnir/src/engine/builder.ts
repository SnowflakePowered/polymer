import type { Member, QmlObject, ScriptValue, Value } from "../qml/ast";
import { Context } from "./context";
import type { Engine } from "./engine";
import { QmlFile, type QObjectType } from "./file";
import { QObject } from "./object";

type Holder = QObject | Record<string, unknown>;
type Extensions = { defaultComponent?: string; rowScripts?: readonly string[]; rowParams?: string };

/** Instantiates a QML object tree: ids and declarations first, then bindings, then completion. */
export class Builder {
  private queue: (() => void)[] = [];
  private latest = new WeakMap<object, Map<string, () => void>>();
  private created: QObject[] = [];

  constructor(private engine: Engine) {}

  instantiate(definition: QmlObject, context: Context, parent: QObject | null): QObject {
    if (definition.type === "Component") return this.component(definition, context, parent);
    const type = context.file.type(definition.type);
    if (!type) console.warn(`sleipnir: ${context.file.path}:${definition.line}: unknown type ${definition.type}`);
    const object = type instanceof QmlFile ? this.fromFile(type, context, parent) : this.construct(type ?? this.engine.builtin("Item")!, context, parent);
    const id = definition.members.find(member => member.kind === "binding" && member.path.length === 1 && member.path[0] === "id") as Extract<Member, { kind: "binding" }> | undefined;
    if (id?.value.kind === "script") context.ids[id.value.source.trim()] = object;
    context.contextObject ??= object;
    this.apply(definition, context, object);
    return object;
  }

  private construct(type: QObjectType, context: Context, parent: QObject | null) {
    const object = new (type as unknown as new () => QObject)();
    object.qmlContext = context;
    parent?.adopt(object);
    this.created.push(object);
    return object;
  }

  private fromFile(file: QmlFile, outer: Context, parent: QObject | null) {
    const context = new Context(file, outer);
    const object = this.instantiate(file.document.root, context, parent);
    const fallback = file.document.root.members.find(member => member.kind === "property" && member.default);
    if (fallback?.kind === "property") object.defaultProperty = fallback.name;
    return object;
  }

  /** The object children declared inside `object` belong to: the target of its default property when that aliases another object's children. */
  private childHost(object: QObject) {
    const target = object.defaultProperty ? object.aliasTarget(object.defaultProperty) : null;
    return target?.property && ["data", "children", "resources"].includes(target.property) ? target.object : object;
  }

  private component(definition: QmlObject, context: Context, parent: QObject | null) {
    const child = definition.members.find(member => member.kind === "child");
    const component = new QmlComponent(this.engine, child?.kind === "child" ? child.object : definition, context);
    const id = definition.members.find(member => member.kind === "binding" && member.path[0] === "id");
    if (id?.kind === "binding" && id.value.kind === "script") context.ids[id.value.source.trim()] = component;
    parent?.own(component);
    return component;
  }

  private apply(definition: QmlObject, context: Context, object: QObject) {
    for (const member of definition.members) this.declare(member, context, object);
    for (const member of definition.members) this.member(member, context, object);
  }

  private declare(member: Member, context: Context, object: QObject) {
    if (member.kind === "property" && member.type === "alias") object.declareAlias(member.name, () => this.alias(member.value, context, object));
    else if (member.kind === "property") object.declare(member.name, { type: member.type });
    else if (member.kind === "signal") object.declareSignal(member.name, member.params);
    else if (member.kind === "function") {
      const compiled = this.engine.compile("function", member.body, `${context.file.path}:${member.line}`, member.params);
      object.declareFunction(member.name, compiled.call(object, context.scope(object)));
    }
  }

  private alias(value: Value | undefined, context: Context, object: QObject) {
    if (value?.kind !== "script") return null;
    const [first, ...rest] = value.source.trim().split(".");
    let target = (context.lookup(first, object) as Record<string, unknown> | null)?.[first];
    for (const segment of rest.slice(0, -1)) target = (target as Record<string, unknown> | undefined)?.[segment];
    if (!(target instanceof QObject)) return null;
    return { object: target, property: rest[rest.length - 1] };
  }

  private member(member: Member, context: Context, object: QObject) {
    if (member.kind === "property" && member.value && member.type !== "alias") this.assign(object, [member.name], member.value, context);
    else if (member.kind === "binding" && !(member.path.length === 1 && member.path[0] === "id")) this.assign(object, member.path, member.value, context);
    else if (member.kind === "child" && member.object.on) this.valueSource(member.object, context, object);
    else if (member.kind === "child" && (object.constructor as Extensions).defaultComponent) {
      const component = new QmlComponent(this.engine, member.object, context);
      object.own(component);
      object.property((object.constructor as Extensions).defaultComponent!)!.set(component);
    }
    else if (member.kind === "child") this.instantiate(member.object, context, this.childHost(object));
  }

  private valueSource(definition: QmlObject, context: Context, object: QObject) {
    const source = this.instantiate(definition, context, null) as QObject & { attachTo?(target: QObject, property: string): void };
    object.own(source);
    this.queue.push(() => source.attachTo?.(object, definition.on!));
  }

  private holder(object: QObject, path: readonly string[]): Holder | null {
    let holder: Holder | null = object;
    for (const segment of path) {
      if (!holder) return null;
      const type = /^[A-Z]/.test(segment) ? this.engine.builtin(segment) : null;
      holder = type ? this.engine.attachment(type, object, true) : (holder as Record<string, unknown>)[segment] as Holder | null;
    }
    return holder;
  }

  private assign(object: QObject, path: readonly string[], value: Value, context: Context) {
    const holder = this.holder(object, path.slice(0, -1));
    const name = path[path.length - 1];
    const label = `${context.file.path}:${value.kind === "script" ? value.line : 0} ${path.join(".")}`;
    const accepting = object as { accept?(name: string, evaluate: () => unknown, literal: boolean): void };
    if (!holder && accepting.accept && value.kind === "script") return accepting.accept(path.join("."), this.evaluator(value, context, object, label, undefined), !!value.literal);
    if (!holder) return console.warn(`sleipnir: ${label}: no such property group`);
    if (/^on[A-Z]/.test(name) && value.kind === "script" && holder instanceof QObject && !holder.property(name)) return this.handler(holder, name, value, context, object, label);
    const bindings = this.latest.get(holder) ?? new Map<string, () => void>();
    if (value.kind === "script" && value.literal && holder instanceof QObject && holder.property(name)?.owner === holder) {
      bindings.delete(name);
      return this.script(holder, name, value, context, object, label);
    }
    if (value.kind === "script") {
      const run = () => {
        if (bindings.get(name) === run) this.script(holder, name, value, context, object, label);
      };
      this.latest.set(holder, bindings.set(name, run));
      return this.queue.push(run);
    }
    bindings.delete(name);
    const property = holder instanceof QObject ? holder.property(name) : undefined;
    const result = value.kind === "list" ? value.items.map(item => this.instance(item, property?.type, context, object)) : this.instance(value.object, property?.type, context, object);
    if (property) property.set(result);
    else (holder as Record<string, unknown>)[name] = result;
  }

  private instance(definition: QmlObject, type: string | undefined, context: Context, owner: QObject) {
    if (type === "Component" && definition.type !== "Component") return new QmlComponent(this.engine, definition, context);
    const object = this.instantiate(definition, context, null);
    owner.own(object);
    return object;
  }

  private script(holder: Holder, name: string, value: ScriptValue, context: Context, scope: QObject, label: string) {
    const property = holder instanceof QObject ? holder.property(name) : undefined;
    const accepting = holder as { accept?(name: string, evaluate: () => unknown, literal: boolean): void };
    if (holder instanceof QObject && !property && accepting.accept) return accepting.accept(name, this.evaluator(value, context, scope, label, undefined), !!value.literal);
    const group = holder instanceof QObject && !property ? (holder as unknown as Record<string, unknown>)[name] : null;
    if (group instanceof QObject) {
      const evaluate = this.evaluator(value, context, scope, label, undefined);
      for (const key of Object.keys(Object(evaluate()))) group.property(key)?.bind(() => (Object(evaluate()) as Record<string, unknown>)[key], label);
      return;
    }
    if (holder instanceof QObject && !property) return console.warn(`sleipnir: ${label}: no property ${name}`);
    if (property && holder instanceof QObject && (holder.constructor as Extensions).rowScripts?.includes(name)) {
      const params = (holder.constructor as Extensions).rowParams ?? "model,index", body = value.block ? value.source : `return (${value.source}\n);`;
      const run = this.engine.compile("function", params.startsWith("model,") ? `with(model ?? {}){${body}\n}` : body, label, params).call(scope, context.scope(scope));
      return property.set((...args: unknown[]) => {
        try {
          return run(...args);
        } catch (error) {
          console.warn(`sleipnir: ${label}: ${error}`);
        }
      });
    }
    if (value.literal) {
      if (property) property.set(value.literal.value);
      else (holder as Record<string, unknown>)[name] = value.literal.value;
      return;
    }
    const evaluate = this.evaluator(value, context, scope, label, property);
    if (property) property.bind(evaluate, label);
    else (holder as Record<string, unknown>)[name] = evaluate();
  }

  private evaluator(value: ScriptValue, context: Context, scope: QObject, label: string, property: { peek(): unknown } | undefined) {
    if (value.literal) {
      const literal = value.literal.value;
      return () => literal;
    }
    const compiled = this.engine.compile(value.block ? "block" : "expression", value.source, label);
    const proxy = context.scope(scope);
    return () => {
      try {
        return compiled.call(scope, proxy);
      } catch (error) {
        if (!(error instanceof TypeError)) console.warn(`sleipnir: ${label}: ${error}`);
        return property?.peek();
      }
    };
  }

  private handler(holder: QObject, name: string, value: ScriptValue, context: Context, scope: QObject, label: string) {
    const router = holder as QObject & { route?(name: string, compile: (params: readonly string[]) => Function): void };
    const compile = (params: readonly string[]) => this.engine.compile(value.callable ? "expression" : "function", value.source, label, params.join(",")).call(scope, context.scope(scope)).bind(scope);
    if (router.route) return router.route(name, compile);
    const signal = holder.signal(name[2].toLowerCase() + name.slice(3));
    if (!signal) return console.warn(`sleipnir: ${label}: no signal for ${name}`);
    signal.connect(compile(signal.params));
  }

  finish() {
    for (let index = 0; index < this.queue.length; index++) this.queue[index]();
    const created = this.created;
    this.queue = [];
    this.created = [];
    for (const object of created) object.componentComplete();
    for (const object of created) object.attachments.get("Component")?.signal("completed")?.emit();
    return created;
  }
}

/** A `Component` declaration, or an object assigned to a component-typed property, that instantiates on demand. */
export class QmlComponent extends QObject {
  static override readonly methods: typeof QObject.methods = ["createObject"];

  constructor(private engine: Engine, readonly definition: QmlObject, readonly declaredIn: Context) {
    super();
    this.qmlContext = declaredIn;
  }

  create(parent: QObject | null, model: QObject | null = null, configure?: (object: QObject) => void) {
    const builder = new Builder(this.engine);
    const context = new Context(this.declaredIn.file, this.declaredIn, model);
    const object = builder.instantiate(this.definition, context, parent);
    configure?.(object);
    builder.finish();
    return object;
  }

  createObject(parent: QObject | null, properties: Record<string, unknown> = {}) {
    return this.create(parent, null, object => Object.assign(object, properties));
  }
}
