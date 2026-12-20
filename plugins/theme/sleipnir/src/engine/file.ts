import { parse } from "acorn";
import type { Import, QmlDocument } from "../qml/ast";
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
  private types = new Map<string, ResolvedType | null>();

  constructor(readonly engine: Engine, readonly path: string) {
    this.dir = path.replace(/\/?[^/]*$/, "");
  }

  get document() {
    this.parsed ??= QmlParser.parse(this.engine.text(this.path) ?? "", this.path);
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

  private localType(name: string): ResolvedType | null {
    const directories = [this.dir, ...this.imported().filter(item => item.file).map(item => this.engine.join(this.dir, item.uri))];
    for (const directory of directories) {
      const file = this.engine.file(this.engine.join(directory, `${name}.qml`));
      if (file) return file;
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
    if (source) return this.script(source);
    const builtin = this.engine.builtin(name);
    return builtin ? this.engine.typeNamespace(builtin, object) : undefined;
  }

  private script(source: Import) {
    if (this.scripts.has(source.uri)) return this.scripts.get(source.uri);
    const value = source.uri.endsWith(".js") ? this.engine.library(this.engine.join(this.dir, source.uri)) : {};
    this.scripts.set(source.uri, value);
    return value;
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
