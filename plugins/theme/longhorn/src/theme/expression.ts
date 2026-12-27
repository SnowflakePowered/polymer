export type Value = number | string;
export type Variables = ReadonlyMap<string, Value>;

type Token = { kind: "number" | "string" | "word" | "operator"; text: string; value?: Value };

const operators = ["||", "&&", "==", "!=", "<=", ">=", "<", ">", "+", "-", "*", "/", "%", "!", "?", ":", "(", ")", ",", "."];

export class Expression {
  private tokens: Token[];
  private index = 0;

  private constructor(source: string, private exists: (path: string) => boolean, colors: boolean) {
    this.tokens = Expression.tokenize(source, colors);
  }

  static evaluate(source: string, variables: Variables, exists: (path: string) => boolean = () => false, colors = false): Value {
    const substituted = source.replace(/\$\{([^}]+)\}|\{(system\.[^}]+)\}/g, (_, name: string | undefined, legacy: string | undefined) => {
      const value = variables.get((name ?? legacy)!);
      if (value === undefined) return "\"\"";
      return typeof value === "number" ? String(value) : JSON.stringify(value);
    });
    const parser = new Expression(substituted, exists, colors);
    const result = parser.ternary();
    if (parser.index < parser.tokens.length) throw new Error(`Unexpected '${parser.tokens[parser.index].text}' in ${source}`);
    return result;
  }

  static truthy(value: Value) {
    return typeof value === "number" ? value !== 0 : value !== "" && value !== "0" && value.toLowerCase() !== "false";
  }

  static number(value: Value) {
    return typeof value === "number" ? value : Number.parseFloat(value);
  }

  private static operand(value: Value) {
    const number = Expression.number(value);
    if (Number.isNaN(number)) throw new Error(`'${value}' is not a number`);
    return number;
  }

  private static tokenize(source: string, colors: boolean): Token[] {
    const tokens: Token[] = [];
    let position = 0;
    while (position < source.length) {
      const rest = source.slice(position);
      const space = /^\s+/.exec(rest);
      if (space) { position += space[0].length; continue; }
      const color = colors ? /^[0-9a-fA-F]{6}(?:[0-9a-fA-F]{2})?(?![\w.])/.exec(rest) : null;
      const string = /^"([^"]*)"|^'([^']*)'/.exec(rest);
      const number = /^\d+(?:\.\d+)?|^\.\d+/.exec(rest);
      const word = /^[A-Za-z_][\w.]*/.exec(rest);
      const operator = operators.find(candidate => rest.startsWith(candidate));
      if (color) tokens.push({ kind: "string", text: color[0], value: color[0] });
      else if (string) tokens.push({ kind: "string", text: string[0], value: string[1] ?? string[2] });
      else if (number) tokens.push({ kind: "number", text: number[0], value: Number.parseFloat(number[0]) });
      else if (word) tokens.push({ kind: "word", text: word[0] });
      else if (operator) tokens.push({ kind: "operator", text: operator });
      else throw new Error(`Unexpected character '${rest[0]}'`);
      position += (color ?? string ?? number ?? word)?.[0].length ?? operator!.length;
    }
    return tokens;
  }

  private peek(text: string) {
    const token = this.tokens[this.index];
    return token?.kind === "operator" && token.text === text;
  }

  private take(text: string) {
    if (!this.peek(text)) return false;
    this.index++;
    return true;
  }

  private ternary(): Value {
    const condition = this.or();
    if (!this.take("?")) return condition;
    const whenTrue = this.ternary();
    if (!this.take(":")) throw new Error("Expected ':'");
    const whenFalse = this.ternary();
    return Expression.truthy(condition) ? whenTrue : whenFalse;
  }

  private or(): Value {
    let left = this.and();
    while (this.take("||")) {
      const right = this.and();
      left = Expression.truthy(left) || Expression.truthy(right) ? 1 : 0;
    }
    return left;
  }

  private and(): Value {
    let left = this.comparison();
    while (this.take("&&")) {
      const right = this.comparison();
      left = Expression.truthy(left) && Expression.truthy(right) ? 1 : 0;
    }
    return left;
  }

  private comparison(): Value {
    let left = this.additive();
    for (;;) {
      const operator = ["==", "!=", "<=", ">=", "<", ">"].find(candidate => this.peek(candidate));
      if (!operator) return left;
      this.index++;
      const right = this.additive();
      const a = Expression.number(left), b = Expression.number(right);
      const numeric = !Number.isNaN(a) && !Number.isNaN(b) && String(left).trim() !== "" && String(right).trim() !== "";
      const order = numeric ? a - b : String(left).localeCompare(String(right));
      const results: Record<string, boolean> = { "==": order === 0, "!=": order !== 0, "<=": order <= 0, ">=": order >= 0, "<": order < 0, ">": order > 0 };
      left = results[operator] ? 1 : 0;
    }
  }

  private additive(): Value {
    let left = this.multiplicative();
    for (;;) {
      if (this.take("+")) {
        const right = this.multiplicative();
        left = typeof left === "number" && typeof right === "number" ? left + right : String(left) + String(right);
      } else if (this.take("-")) left = Expression.operand(left) - Expression.operand(this.multiplicative());
      else return left;
    }
  }

  private multiplicative(): Value {
    let left = this.unary();
    for (;;) {
      if (this.take("*")) left = Expression.operand(left) * Expression.operand(this.unary());
      else if (this.take("/")) left = Expression.operand(left) / Expression.operand(this.unary());
      else if (this.take("%")) left = Expression.operand(left) % Expression.operand(this.unary());
      else return left;
    }
  }

  private unary(): Value {
    if (this.take("!")) return Expression.truthy(this.unary()) ? 0 : 1;
    if (this.take("-")) return -Expression.operand(this.unary());
    let value = this.primary();
    while (this.take(".")) {
      const method = this.tokens[this.index++];
      if (method?.kind !== "word" || !this.take("(")) throw new Error("Expected method call");
      value = this.call(method.text.toLowerCase(), [value]);
    }
    return value;
  }

  private primary(): Value {
    const token = this.tokens[this.index++];
    if (!token) throw new Error("Unexpected end of expression");
    if (token.kind === "operator" && token.text === "(") {
      const value = this.ternary();
      if (!this.take(")")) throw new Error("Expected ')'");
      return value;
    }
    if (token.kind === "number" || token.kind === "string") return token.value!;
    if (token.kind !== "word") throw new Error(`Unexpected '${token.text}'`);
    if (this.take("(")) return this.call(token.text.toLowerCase());
    const word = token.text.toLowerCase();
    return word === "true" ? 1 : word === "false" ? 0 : token.text;
  }

  private call(name: string, args: Value[] = []): Value {
    if (!this.take(")")) {
      do args.push(this.ternary()); while (this.take(","));
      if (!this.take(")")) throw new Error("Expected ')'");
    }
    const text = args.map(String);
    const path = text[0] ?? "";
    const functions: Record<string, () => Value> = {
      exists: () => this.exists(path) ? 1 : 0,
      firstfile: () => text.find(file => this.exists(file)) ?? "",
      isdirectory: () => 0,
      empty: () => path === "" ? 1 : 0,
      lower: () => path.toLowerCase(),
      upper: () => path.toUpperCase(),
      trim: () => path.trim(),
      proper: () => path.replace(/\b\w/g, letter => letter.toUpperCase()),
      tointeger: () => Math.trunc(Expression.number(path)),
      toboolean: () => Expression.truthy(path) ? 1 : 0,
      tostring: () => path,
      translate: () => path,
      contains: () => path.includes(text[1]) ? 1 : 0,
      startswith: () => path.startsWith(text[1]) ? 1 : 0,
      endswith: () => path.endsWith(text[1]) ? 1 : 0,
      inlist: () => path.split(",").map(item => item.trim()).includes(text[1]) ? 1 : 0,
      min: () => Math.min(Expression.number(args[0]), Expression.number(args[1])),
      max: () => Math.max(Expression.number(args[0]), Expression.number(args[1])),
      clamp: () => Math.min(Math.max(Expression.number(args[0]), Expression.number(args[1])), Expression.number(args[2])),
      default: () => path === "" ? "Unknown" : path,
      getextension: () => /\.[^./\\]*$/.exec(path)?.[0].toLowerCase() ?? "",
      filename: () => path.split(/[/\\]/).pop() ?? "",
      stem: () => (path.split(/[/\\]/).pop() ?? "").replace(/\.[^.]*$/, ""),
      directory: () => path.replace(/[/\\][^/\\]*$/, ""),
      year: () => path.slice(0, 4),
      month: () => path.slice(4, 6),
      day: () => path.slice(6, 8),
      date: () => path.length >= 8 ? `${path.slice(4, 6)}/${path.slice(6, 8)}/${path.slice(0, 4)}` : "",
    };
    const fn = functions[name];
    if (!fn) throw new Error(`Unknown function ${name}`);
    return fn();
  }
}
