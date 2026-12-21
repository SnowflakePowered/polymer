import { Parser, parseExpressionAt, type Expression, type Node, type Options } from "acorn";
import type { Import, Member, QmlDocument, QmlObject, ScriptValue, Value } from "./ast";

type StatementParser = { nextToken(): void; parseStatement(context: null, topLevel: boolean, exports: object): Node };
type FunctionNode = Node & { params: Node[]; body: Node };

const OPTIONS: Options = { ecmaVersion: "latest", sourceType: "script", allowReturnOutsideFunction: true, preserveParens: true };
const IDENTIFIER = /[A-Za-z_$][\w$]*(?:\.[A-Za-z_$][\w$]*)*/y;
const SPACE = /(?:\s+|\/\/[^\n]*|\/\*[\s\S]*?\*\/)*/y;
const VERSION = /\d+(?:\.\d+)?/y;
const TOKENS = /\/\/[^\n]*|\/\*[\s\S]*?\*\/|(?<=(?:^|[=(,:!&|?;{}[]|\breturn)\s*)\/(?:[^/\\\n[]|\\.|\[(?:[^\]\\\n]|\\.)*\])+\/[a-z]*|"(?:[^"\\]|\\[\s\S])*"|'(?:[^'\\]|\\[\s\S])*'|`(?:[^`\\]|\\[\s\S])*`|[{}]/g;
const CALLABLE = /(?:function\b|(?:\([^()]*\)|[A-Za-z_$][\w$]*)\s*=>)/y;

export class QmlParser {
  private pos = 0;
  private lines: number[] = [];

  private constructor(private source: string, private path: string) {
    for (let index = source.indexOf("\n"); index >= 0; index = source.indexOf("\n", index + 1)) this.lines.push(index);
    this.source = source.replace(TOKENS, token => /^["']/.test(token) ? token.replace(/\n/g, "\u2028").replace(/\r/g, "\u2029") : token);
  }

  private text(start: number, end?: number, source = this.source) {
    return source.slice(start, end).replace(/\u2028/g, "\\n").replace(/\u2029/g, "");
  }

  static parse(source: string, path: string): QmlDocument {
    return new QmlParser(source, path).document();
  }

  private fail(message: string): never {
    throw new SyntaxError(`${this.path}:${this.line(this.pos)}: ${message}`);
  }

  private line(pos: number) {
    let low = 0, high = this.lines.length;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (this.lines[middle] < pos) low = middle + 1;
      else high = middle;
    }
    return low + 1;
  }

  private skip() {
    SPACE.lastIndex = this.pos;
    SPACE.exec(this.source);
    this.pos = SPACE.lastIndex;
    return this.source[this.pos];
  }

  private match(pattern: RegExp) {
    this.skip();
    pattern.lastIndex = this.pos;
    const found = pattern.exec(this.source);
    if (found) this.pos = pattern.lastIndex;
    return found?.[0] ?? "";
  }

  private identifier() {
    return this.match(IDENTIFIER) || this.fail(`expected a name, found "${this.source.slice(this.pos, this.pos + 20)}"`);
  }

  private expect(character: string) {
    if (this.skip() !== character) this.fail(`expected "${character}"`);
    this.pos++;
  }

  private string() {
    const quote = this.skip();
    const end = this.source.indexOf(quote, this.pos + 1);
    const text = this.source.slice(this.pos + 1, end);
    this.pos = end + 1;
    return text;
  }

  private document(): QmlDocument {
    const imports: Import[] = [];
    for (;;) {
      if (this.skip() === ";") this.pos++;
      const start = this.pos;
      const word = this.match(IDENTIFIER);
      if (word === "import") imports.push(this.import());
      else if (word === "pragma") this.match(IDENTIFIER);
      else {
        this.pos = start;
        break;
      }
    }
    return { path: this.path, imports, root: this.object(this.identifier()) };
  }

  private import(): Import {
    const quoted = this.skip() === "\"" || this.skip() === "'";
    const uri = quoted ? this.string() : this.identifier();
    this.match(VERSION);
    const start = this.pos;
    if (this.match(IDENTIFIER) === "as") return { uri, file: quoted && !uri.startsWith("qrc:"), qualifier: this.identifier() };
    this.pos = start;
    return { uri, file: quoted && !uri.startsWith("qrc:") };
  }

  private object(type: string, on?: string): QmlObject {
    const line = this.line(this.pos);
    this.expect("{");
    const members: Member[] = [];
    while (this.skip() !== "}") {
      if (this.pos >= this.source.length) this.fail("unterminated object");
      if (this.source[this.pos] === ";" || this.source[this.pos] === ",") this.pos++;
      else members.push(...this.member([]));
    }
    this.pos++;
    return { type, on, members, line };
  }

  private member(prefix: readonly string[]): Member[] {
    const start = this.pos;
    const word = this.identifier();
    if (!prefix.length && /^(property|readonly|default|required)$/.test(word) && /^[A-Za-z]/.test(this.skip())) return [this.property(word)];
    if (!prefix.length && word === "signal") return [this.signal()];
    if (!prefix.length && word === "function") {
      this.pos = start;
      return [this.function()];
    }
    if (!prefix.length && word === "enum") return this.skipBlock();
    return this.named(word, prefix);
  }

  private named(name: string, prefix: readonly string[]): Member[] {
    const next = this.skip();
    if (next === ":") {
      this.pos++;
      const path = [...prefix, ...name.split(".")];
      return [{ kind: "binding", path, value: this.value(/^on[A-Z]/.test(path[path.length - 1])) }];
    }
    if (next === "{" && /^[a-z]/.test(name.split(".").pop() ?? "")) return this.group([...prefix, ...name.split(".")]);
    if (next === "{") return [{ kind: "child", object: this.object(name) }];
    if (this.match(IDENTIFIER) === "on") {
      const target = this.identifier();
      return [{ kind: "child", object: this.object(name, target) }];
    }
    return this.fail(`unexpected "${next}" after ${name}`);
  }

  private group(path: readonly string[]): Member[] {
    this.expect("{");
    const members: Member[] = [];
    while (this.skip() !== "}") {
      if (this.source[this.pos] === ";" || this.source[this.pos] === ",") this.pos++;
      else members.push(...this.member(path));
    }
    this.pos++;
    return members;
  }

  private skipBlock(): Member[] {
    this.expect("{");
    this.pos = this.source.indexOf("}", this.pos) + 1;
    return [];
  }

  private property(first: string): Member {
    let word = first, readonly = false, fallback = false;
    while (word !== "property") {
      readonly ||= word === "readonly";
      fallback ||= word === "default";
      word = this.identifier();
    }
    let type = this.identifier();
    if (this.skip() === "<") {
      this.pos = this.source.indexOf(">", this.pos) + 1;
      type = "list";
    }
    const name = this.identifier();
    if (this.skip() !== ":") return { kind: "property", name, type, readonly, default: fallback };
    this.pos++;
    return { kind: "property", name, type, readonly, default: fallback, value: this.value(false) };
  }

  private signal(): Member {
    const name = this.identifier();
    if (this.skip() !== "(") return { kind: "signal", name, params: [] };
    const end = this.source.indexOf(")", this.pos);
    const params = this.source.slice(this.pos + 1, end).split(",").map(param => param.trim().split(/\s+/).pop() ?? "").filter(Boolean);
    this.pos = end + 1;
    return { kind: "signal", name, params };
  }

  private parseStatement(start: number) {
    const parser = new (Parser as unknown as new (options: Options, input: string, start: number) => StatementParser)(OPTIONS, this.source, start);
    parser.nextToken();
    return parser.parseStatement(null, true, {});
  }

  private function(): Member {
    this.skip();
    const node = this.parseStatement(this.pos) as FunctionNode & { id: Node & { name: string } };
    this.pos = node.end;
    const params = node.params.map(param => this.source.slice(param.start, param.end)).join(",");
    return { kind: "function", name: node.id.name, params, body: this.text(node.body.start + 1, node.body.end - 1), line: this.line(node.start) };
  }

  private objectAhead() {
    const start = this.pos;
    const name = this.match(IDENTIFIER);
    const found = !!name && /^[A-Z]/.test(name.split(".").pop() ?? "") && this.skip() === "{";
    this.pos = start;
    return found;
  }

  private value(handler: boolean): Value {
    const next = this.skip();
    if (next === "[") {
      const start = this.pos;
      this.pos++;
      if (this.objectAhead()) return this.list();
      this.pos = start;
    }
    if (this.objectAhead()) return { kind: "object", object: this.object(this.identifier()) };
    CALLABLE.lastIndex = this.pos;
    if (handler && CALLABLE.test(this.source)) return this.callable();
    const start = this.pos, attempts = handler ? [this.statement] : next === "{" ? [this.statement, this.expression] : [this.expression, this.statement];
    for (const attempt of attempts) {
      try {
        return attempt.call(this);
      } catch (error) {
        this.pos = start;
        if (next !== "{" && attempt === attempts[attempts.length - 1]) throw error;
      }
    }
    return this.braces();
  }

  private callable(): ScriptValue {
    const node = parseExpressionAt(this.source, this.pos, OPTIONS);
    this.pos = node.end;
    return { kind: "script", source: this.text(node.start, node.end), block: false, callable: true, line: this.line(node.start) };
  }

  private braces(): ScriptValue {
    const start = this.pos;
    let depth = 0;
    TOKENS.lastIndex = start;
    for (let token = TOKENS.exec(this.source); token; token = TOKENS.exec(this.source)) {
      depth += token[0] === "{" ? 1 : token[0] === "}" ? -1 : 0;
      if (depth) continue;
      this.pos = TOKENS.lastIndex;
      return { kind: "script", source: this.text(start + 1, this.pos - 1), block: true, line: this.line(start) };
    }
    return this.fail("unterminated script");
  }

  private list(): Value {
    const items: QmlObject[] = [];
    while (this.skip() !== "]") {
      if (this.source[this.pos] === ",") this.pos++;
      else items.push(this.object(this.identifier()));
    }
    this.pos++;
    return { kind: "list", items };
  }

  private statement(): ScriptValue {
    const node = this.parseStatement(this.pos);
    this.pos = node.end;
    const line = this.line(node.start);
    const tails: number[] = [];
    QmlParser.tails(node, tails);
    let source = this.source.slice(0, node.end);
    for (const tail of tails.sort((a, b) => b - a)) source = `${source.slice(0, tail)}return ${source.slice(tail)}`;
    const block = node.type === "BlockStatement";
    return { kind: "script", source: this.text(node.start + (block ? 1 : 0), block ? -1 : undefined, source), block: true, line };
  }

  private static tails(node: Node, tails: number[]) {
    const statement = node as Node & { body?: Node[]; consequent?: Node; alternate?: Node | null };
    if (node.type === "ExpressionStatement") tails.push(node.start);
    else if (node.type === "BlockStatement" && statement.body!.length) QmlParser.tails(statement.body![statement.body!.length - 1], tails);
    else if (node.type === "IfStatement") [statement.consequent!, statement.alternate].forEach(branch => branch && QmlParser.tails(branch, tails));
  }

  private expression(): ScriptValue {
    const node = parseExpressionAt(this.source, this.pos, OPTIONS);
    this.pos = node.end;
    if (this.skip() === ";") this.pos++;
    return { kind: "script", source: this.text(node.start, node.end), block: false, literal: QmlParser.literal(node), line: this.line(node.start) };
  }

  private static literal(node: Expression): { value: unknown } | undefined {
    if (node.type === "Literal" && !("regex" in node)) return { value: typeof node.value === "string" ? node.value.replace(/\u2028/g, "\n").replace(/\u2029/g, "") : node.value };
    if (node.type === "UnaryExpression" && node.operator === "-" && node.argument.type === "Literal" && typeof node.argument.value === "number") return { value: -node.argument.value };
    return undefined;
  }
}
