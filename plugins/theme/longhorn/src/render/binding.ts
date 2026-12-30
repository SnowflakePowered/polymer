import { Expression } from "../theme/expression";
import type { PropertyType } from "../theme/properties";
import { Color } from "@polymer-fe/theme-shell/color";
import { DeviceStatus } from "../data/status";
import { ThemeFiles } from "../theme/files";
import type { PropertyValue } from "../theme/model";

export type Bound = string | number | boolean | Bindable | null;

export interface Bindable {
  readonly kind: string;
  get(name: string): Bound;
}

export class GlobalBinding implements Bindable {
  readonly kind = "global";
  static get architecture() {
    const cpu = window.Polymer.sys.osIdentifier.split("-").at(-1) ?? "";
    return ({ x64: "x86_64", arm64: "aarch64" } as Record<string, string>)[cpu] ?? cpu;
  }

  constructor(private screen: { width: number; height: number }) {}

  get(name: string): Bound {
    const values: Record<string, Bound> = {
      help: true, clock: true, architecture: GlobalBinding.architecture, cheevos: false, cheevosUser: "", netplay: "false",
      network: !!DeviceStatus.shared.network?.connected, battery: DeviceStatus.shared.battery !== null, screenWidth: this.screen.width, width: this.screen.width,
      screenHeight: this.screen.height, height: this.screen.height, vertical: this.screen.height > this.screen.width,
    };
    return values[name] ?? null;
  }
}

export class Binder {
  constructor(private scopes: readonly Bindable[], private exists: (path: string) => boolean = path => ThemeFiles.exists(path) || /^[a-z]+:/i.test(path)) {}

  with(scope: Bindable) {
    return new Binder([scope, ...this.scopes], this.exists);
  }

  private static display(value: Bound, defaults: boolean) {
    const text = typeof value === "boolean" ? value ? "YES" : "NO" : value === null || typeof value === "object" ? "" : String(value);
    if (!defaults) return text;
    return text === "" ? "Unknown" : text === "0" ? "None" : text;
  }

  private static evaluable(value: Bound) {
    if (typeof value === "boolean") return value ? "1" : "0";
    if (typeof value === "number") return String(value);
    return `"${(value === null || typeof value === "object" ? "" : value).replaceAll("\"", "")}"`;
  }

  private resolve(scope: Bindable, name: string): Bound {
    let current: Bindable = scope;
    let property = name;
    for (const part of name.split(":")) {
      property = part;
      const value = current.get(part);
      if (!value || typeof value !== "object") break;
      current = value;
      property = "name";
    }
    return current.get(property);
  }

  bind(expression: string, defaults: boolean) {
    let display = expression.replaceAll("{binding:", "{system:").replaceAll("{collection:", "{game:collection:");
    let evaluable = display;
    for (const scope of this.scopes) {
      const pattern = new RegExp(`\\{${scope.kind}:([^}]+)\\}`, "g");
      evaluable = evaluable.replace(pattern, (_, name: string) => Binder.evaluable(this.resolve(scope, name)));
      display = display.replace(pattern, (_, name: string) => Binder.display(this.resolve(scope, name), defaults));
    }
    display = display.replace(/\{[a-z]+:[^}]+\}/gi, "");
    evaluable = evaluable.replace(/\{[a-z]+:[^}]+\}/gi, "\"\"");
    return { display, evaluable };
  }

  value(expression: string, type: PropertyType, defaults = false, property = ""): PropertyValue {
    const { display, evaluable } = this.bind(expression, defaults);
    const unique = /^\{[^{}]+\}$/.test(expression.trim());
    const colors = property.toLowerCase().includes("color");
    const evaluate = () => Expression.evaluate(evaluable, new Map(), this.exists, colors);
    try {
      switch (type) {
        case "BOOLEAN":
          if (evaluable.trim() === "1" || evaluable.trim() === "0") return evaluable.trim() === "1";
          return !unique && Expression.truthy(evaluate());
        case "FLOAT":
          return unique ? Number.parseFloat(display) || 0 : Expression.number(evaluate());
        case "COLOR":
          return Color.parse(unique ? display : String(evaluate()));
        default:
          return (unique ? display : String(evaluate())).trim();
      }
    } catch {
      return type === "BOOLEAN" ? false : type === "FLOAT" ? Number.parseFloat(display) || 0 : type === "COLOR" ? Color.parse(display) : display.trim();
    }
  }
}
