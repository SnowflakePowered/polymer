import type { PropertyType } from "./properties";

export type PropertyValue = string | number | boolean | readonly number[];

export type Animation = {
  property: string;
  type: PropertyType;
  from?: PropertyValue;
  to?: PropertyValue;
  begin: number;
  duration: number;
  repeat: number;
  autoReverse: boolean;
  easing: string;
  enabled: boolean;
  enabledExpression?: string;
};

export type Storyboard = {
  event: string;
  repeat: number;
  repeatAt: number;
  animations: Animation[];
};

export class ThemeElement {
  type = "";
  extra = 0;
  readonly properties = new Map<string, PropertyValue>();
  readonly bindings = new Map<string, string>();
  readonly children: [string, ThemeElement][] = [];
  readonly storyboards = new Map<string, Storyboard>();

  clone(): ThemeElement {
    const copy = new ThemeElement();
    copy.type = this.type;
    copy.extra = this.extra;
    this.properties.forEach((value, key) => copy.properties.set(key, value));
    this.bindings.forEach((value, key) => copy.bindings.set(key, value));
    this.children.forEach(([name, child]) => copy.children.push([name, child.clone()]));
    this.storyboards.forEach((value, key) => copy.storyboards.set(key, value));
    return copy;
  }

  has(name: string) {
    return this.properties.has(name) || this.bindings.has(name);
  }

  number(name: string, fallback: number) {
    const value = this.properties.get(name);
    return typeof value === "number" ? value : fallback;
  }

  pair(name: string): readonly [number, number] | undefined {
    const value = this.properties.get(name);
    return Array.isArray(value) ? [value[0], value[1]] : undefined;
  }

  string(name: string, fallback = "") {
    const value = this.properties.get(name);
    return typeof value === "string" ? value : fallback;
  }

  bool(name: string, fallback: boolean) {
    const value = this.properties.get(name);
    return typeof value === "boolean" ? value : fallback;
  }

  child(name: string) {
    return this.children.find(([key]) => key === name)?.[1];
  }
}

export class ThemeView {
  readonly elements = new Map<string, ThemeElement>();
  isCustom = false;
  baseType = "";
  readonly baseTypes: string[] = [];
  displayName = "";

  element(name: string, type?: string) {
    const element = this.elements.get(name);
    return element && (!type || element.type === type) ? element : undefined;
  }
}

export type Subset = { subset: string; name: string; displayName: string; title: string; appliesTo: string[] };
