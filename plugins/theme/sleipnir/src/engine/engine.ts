import { QmlFile, type QObjectType } from "./file";
import { QObject } from "./object";

export type ThemeSource = Readonly<{ text(path: string): string | undefined; url(path: string): string }>;
export type Attachable = QObjectType & { attach?(object: QObject, create: boolean): QObject | null };
export type ScriptKind = "expression" | "block" | "function";

/** Resolves files, types, globals and compiled scripts for one loaded Pegasus theme. */
export class Engine {
  private files = new Map<string, QmlFile | null>();
  private compiled = new Map<string, Function>();
  private namespaces = new WeakMap<QObject, Map<QObjectType, unknown>>();
  private globalScope: object;

  constructor(private source: ThemeSource, private builtins: ReadonlyMap<string, QObjectType>, private globals: Record<string, unknown>) {
    this.globalScope = new Proxy(Object.create(null), {
      has: (_target, key) => typeof key === "string" && key in this.globals,
      get: (_target, key) => typeof key === "string" ? this.globals[key] : undefined,
    });
    const engine = this;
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
      : kind === "block" ? `with(__scope){${source}\n}`
      : `with(__scope){return function(${params}){${source}\n};}`;
    try {
      compiled = new Function("__scope", body);
    } catch (error) {
      console.error(`sleipnir: ${label}: ${error}`);
      compiled = () => undefined;
    }
    this.compiled.set(key, compiled);
    return compiled;
  }

  library(path: string) {
    const source = (this.text(path) ?? "").replace(/^\s*\.(pragma|import)\b.*$/gm, "");
    try {
      const names = QmlFile.exports(source);
      return new Function("__scope", `with(__scope){${source}\nreturn {${names.join(",")}};}`)(this.globalScope);
    } catch (error) {
      console.error(`sleipnir: ${path}: ${error}`);
      return {};
    }
  }
}
