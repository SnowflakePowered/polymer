import { parse, type ImportDeclaration, type ModuleDeclaration, type Statement } from "acorn";
import type { Import, QmlDocument, QmlObject } from "../qml/ast";
import { QmlParser } from "../qml/parser";
import type { Engine } from "./engine";
import { QObject } from "./object";

export type QObjectType = Function & Pick<typeof QObject, "properties" | "signals" | "methods" | "enums">;
export type ResolvedType = QObjectType | QmlFile;

/** One parsed `.qml` document of the theme, with the types and script namespaces its imports bring in. */
export class QmlFile {
  readonly dir: string;
  private parsed: QmlDocument | null = null;
  private scripts = new Map<string, unknown>();
  private qt: object | null = null;
  private types = new Map<string, ResolvedType | null>();

  constructor(readonly engine: Engine, readonly path: string, private readonly inline?: string) {
    this.dir = path.replace(/\/?[^/]*$/, "");
  }

  get document() {
    this.parsed ??= QmlParser.parse(this.inline ?? this.engine.text(this.path) ?? "", this.path);
    return this.parsed;
  }

  url(path: string) {
    if (!path || /^[a-z][a-z0-9+.-]*:/i.test(path)) return path;
    return this.engine.url(this.engine.join(this.dir, path));
  }

  private imported(qualifier?: string) {
    return this.document.imports.filter(item => item.qualifier === qualifier);
  }

  type(name: string): ResolvedType | null {
    if (this.types.has(name)) return this.types.get(name)!;
    const found = name.includes(".") ? this.qualifiedType(name) : this.localType(name);
    this.types.set(name, found);
    return found;
  }

  private get directories() {
    return [this.dir, ...this.imported().filter(item => item.file).map(item => this.engine.join(this.dir, item.uri))];
  }

  private localType(name: string): ResolvedType | null {
    for (const directory of this.directories) {
      const entry = this.engine.module(directory).get(name);
      const file = entry && !entry.singleton ? this.engine.file(entry.path) : this.engine.file(this.engine.join(directory, `${name}.qml`));
      if (file && !entry?.singleton) return file;
    }
    return this.engine.builtin(name);
  }

  private qualifiedType(name: string): ResolvedType | null {
    const [qualifier, type] = name.split(".");
    const source = this.imported(qualifier)[0];
    if (!source) return null;
    if (source.file) return this.engine.file(this.engine.join(this.engine.join(this.dir, source.uri), `${type}.qml`));
    return this.engine.builtin(`${source.uri}/${type}`) ?? this.engine.builtin(type);
  }

  namespace(name: string, object: QObject): unknown {
    const source = this.imported(name)[0];
    if (source) return this.script(source, object);
    if (name === "Qt") return this.qt ??= Object.assign(Object.create(this.engine.global("Qt")!.Qt as object), { resolvedUrl: (url: unknown) => this.engine.url(this.engine.join(this.dir, String(url))) });
    const builtin = this.engine.builtin(name);
    if (builtin) return this.engine.typeNamespace(builtin, object);
    const entry = this.directories.map(directory => this.engine.module(directory).get(name)).find(found => found?.singleton);
    return entry ? this.engine.singleton(entry.path) ?? undefined : undefined;
  }

  private script(source: Import, object: QObject) {
    if (this.scripts.has(source.uri)) return this.scripts.get(source.uri);
    const context = object.qmlContext, scope = context ? context.scope(context.contextObject ?? object) : undefined;
    const value = /\.m?js$/.test(source.uri) ? this.engine.library(this.engine.join(this.dir, source.uri), scope) : {};
    this.scripts.set(source.uri, value);
    return value;
  }

  unknownType(object: QmlObject): string | null {
    if (object.type !== "Component" && !this.type(object.type)) return object.type;
    for (const member of object.members) {
      const value = member.kind === "child" ? { kind: "object" as const, object: member.object } : member.kind === "binding" || member.kind === "property" ? member.value : undefined;
      const objects = value?.kind === "object" ? [value.object] : value?.kind === "list" ? value.items : [];
      for (const child of objects) {
        const unknown = this.unknownType(child);
        if (unknown) return unknown;
      }
    }
    return null;
  }

  static module(source: string) {
    const program = parse(source, { ecmaVersion: "latest", sourceType: "module" }), names: string[] = [];
    let output = "", last = 0;
    for (const node of program.body) {
      const replacement = QmlFile.rewrite(node, source, names);
      if (replacement === null) continue;
      output += source.slice(last, node.start) + replacement;
      last = node.end;
    }
    return { source: output + source.slice(last), names };
  }

  private static rewrite(node: Statement | ModuleDeclaration, source: string, names: string[]) {
    if (node.type === "ImportDeclaration") return QmlFile.importer(node);
    if (node.type === "ExportDefaultDeclaration") {
      names.push("default:__default");
      return `const __default = ${source.slice(node.declaration.start, node.declaration.end)};`;
    }
    if (node.type !== "ExportNamedDeclaration") return null;
    for (const specifier of node.specifiers) names.push(`${source.slice(specifier.exported.start, specifier.exported.end)}:${source.slice(specifier.local.start, specifier.local.end)}`);
    if (!node.declaration) return "";
    names.push(...QmlFile.exports(source.slice(node.declaration.start, node.declaration.end)));
    return source.slice(node.declaration.start, node.declaration.end);
  }

  private static importer(node: ImportDeclaration) {
    const module = `__import(${JSON.stringify(node.source.value)})`;
    return node.specifiers.map(specifier => {
      if (specifier.type === "ImportNamespaceSpecifier") return `const ${specifier.local.name} = ${module};`;
      if (specifier.type === "ImportDefaultSpecifier") return `const ${specifier.local.name} = ${module}.default;`;
      const imported = specifier.imported.type === "Identifier" ? specifier.imported.name : String(specifier.imported.value);
      return `const ${specifier.local.name} = ${module}[${JSON.stringify(imported)}];`;
    }).join("\n");
  }

  static exports(source: string) {
    const program = parse(source, { ecmaVersion: "latest", sourceType: "script", allowReturnOutsideFunction: true });
    return program.body.flatMap(node => {
      if (node.type === "FunctionDeclaration") return [node.id.name];
      if (node.type === "VariableDeclaration") return node.declarations.flatMap(item => item.id.type === "Identifier" ? [item.id.name] : []);
      return [];
    });
  }
}
