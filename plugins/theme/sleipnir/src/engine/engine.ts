import { Builder } from "./builder";
import { Context } from "./context";
import { QmlFile, type QObjectType } from "./file";
import { QObject } from "./object";

export type ThemeSource = Readonly<{ text(path: string): string | undefined; url(path: string): string }>;
export type Attachable = QObjectType & { attach?(object: QObject, create: boolean): QObject | null };
export type ScriptKind = "expression" | "block" | "function";
type ModuleEntry = Readonly<{ path: string; singleton: boolean }>;

/** Resolves files, types, globals and compiled scripts for one loaded Pegasus theme. */
export class Engine {
  private files = new Map<string, QmlFile | null>();
  private compiled = new Map<string, Function>();
  private namespaces = new WeakMap<QObject, Map<QObjectType, unknown>>();
  private globalScope: object;
  private modules = new Map<string, ReadonlyMap<string, ModuleEntry>>();
  private singletons = new Map<string, QObject | null>();

  constructor(private source: ThemeSource, private builtins: ReadonlyMap<string, QObjectType>, private globals: Record<string, unknown>) {
    this.globalScope = new Proxy(Object.create(null), {
      has: (_target, key) => typeof key === "string" && key in this.globals,
      get: (_target, key) => typeof key === "string" ? this.globals[key] : undefined,
    });
    const engine = this;
    if (globals.Qt) Object.assign(globals.Qt, { createQmlObject: (qml: unknown, parent: QObject | null) => this.inline(new QmlFile(this, "inline.qml", String(qml)), parent) });
    for (const [name, type] of builtins) {
      if (!(type as Attachable).attach || !/^[A-Z]/.test(name)) continue;
      Object.defineProperty(QObject.prototype, name, { configurable: true, get() { return engine.typeNamespace(type, this); } });
    }
  }

  text(path: string) {
    return this.source.text(path);
  }

  url(path: string) {
    return this.source.url(path);
  }

  join(directory: string, path: string) {
    const parts: string[] = [];
    for (const part of `${path.startsWith("/") ? "" : directory}/${path}`.replaceAll("\\", "/").split("/")) {
      if (part === "" || part === ".") continue;
      if (part === "..") parts.pop();
      else parts.push(part);
    }
    return parts.join("/");
  }

  file(path: string) {
    if (!this.files.has(path)) this.files.set(path, this.text(path) === undefined ? null : new QmlFile(this, path));
    return this.files.get(path)!;
  }

  module(directory: string) {
    let entries = this.modules.get(directory);
    if (entries) return entries;
    const text = this.text(this.join(directory, "qmldir")) ?? "";
    entries = new Map([...text.matchAll(/^\s*(singleton\s+)?([A-Z]\w*)\s+[\d.]+\s+(\S+\.qml)\s*$/gm)].map(([, singleton, name, file]) => [name, { path: this.join(directory, file), singleton: !!singleton }]));
    this.modules.set(directory, entries);
    return entries;
  }

  singleton(path: string) {
    if (this.singletons.has(path)) return this.singletons.get(path)!;
    const file = this.file(path);
    if (!file) return null;
    const builder = new Builder(this), context = new Context(file, null);
    this.singletons.set(path, null);
    const object = builder.instantiate(file.document.root, context, null);
    this.singletons.set(path, object);
    builder.finish();
    return object;
  }

  builtin(name: string) {
    return this.builtins.get(name) ?? null;
  }

  global(name: string): Record<string, unknown> | null {
    return name in this.globals ? this.globals : null;
  }

  attachment(type: QObjectType, object: QObject, create: boolean) {
    return (type as Attachable).attach?.(object, create) ?? null;
  }

  typeNamespace(type: QObjectType, object: QObject) {
    let cache = this.namespaces.get(object);
    if (!cache) this.namespaces.set(object, cache = new Map());
    if (cache.has(type)) return cache.get(type);
    const enums = QObject.enumsOf(type);
    const namespace = new Proxy(Object.create(null), {
      has: () => true,
      get: (_target, key) => typeof key !== "string" ? undefined : key in enums ? enums[key] : (this.attachment(type, object, false) as unknown as Record<string, unknown> | null)?.[key],
      set: (_target, key, value) => {
        const attachment = this.attachment(type, object, true) as unknown as Record<string, unknown> | null;
        if (!attachment || typeof key !== "string") return false;
        attachment[key] = value;
        return true;
      },
    });
    cache.set(type, namespace);
    return namespace;
  }

  compile(kind: ScriptKind, source: string, label: string, params = "") {
    const key = `${kind}\u0000${params}\u0000${source}`;
    let compiled = this.compiled.get(key);
    if (compiled) return compiled;
    const body = kind === "expression" ? `with(__scope){return (${source}\n);}`
      : kind === "block" ? `with(__scope){return (function(){${source}\n}).call(this);}`
      : `with(__scope){return function(${params}){${source}\n};}`;
    for (const attempt of [body, body.replace(/([(,]\s*\{\s*)([A-Za-z_$][\w$]*)\s*=(?![=>])/g, "$1$2:")]) {
      try {
        compiled = new Function("__scope", attempt);
        break;
      } catch (error) {
        if (attempt !== body) console.error(`sleipnir: ${label}: ${error}`);
      }
    }
    compiled ??= () => undefined;
    this.compiled.set(key, compiled);
    return compiled;
  }

  inline(file: QmlFile, parent: QObject | null) {
    const unknown = file.unknownType(file.document.root);
    if (unknown) throw new Error(`${file.path}:${file.document.root.line}: ${unknown} is not a type`);
    const builder = new Builder(this);
    const object = builder.instantiate(file.document.root, new Context(file, null), parent);
    builder.finish();
    return object;
  }

  library(path: string, scope?: object): unknown {
    const raw = this.text(path) ?? "", shared = !scope || path.endsWith(".mjs") || /^\s*\.pragma\s+library\b/m.test(raw);
    const text = raw.replace(/^\s*\.(pragma|import)\b.*$/gm, "");
    try {
      const { source, names } = path.endsWith(".mjs") ? QmlFile.module(text) : { source: text, names: QmlFile.exports(text) };
      const load = (uri: string) => this.library(this.join(path.replace(/[^/]*$/, ""), uri));
      return new Function("__scope", "__import", `with(__scope){${source}\nreturn {${names.join(",")}};}`)(shared ? this.globalScope : scope, load);
    } catch (error) {
      console.error(`sleipnir: ${path}: ${error}`);
      return {};
    }
  }
}
