import { ElementParser } from "./elements";
import { Expression, type Value } from "./expression";
import { ThemeFiles } from "./files";
import { ThemeElement, ThemeView, type Subset } from "./model";
import { supportedFeatures, supportedViews } from "./properties";
import type { XmlNode } from "./xml";

export type ThemeContext = {
  root: string;
  system: string;
  variables: Readonly<Record<string, string>>;
  subsets: Readonly<Record<string, string>>;
  language: string;
  region: string;
  arch: string;
  helpPrompts: boolean;
  screen: { width: number; height: number };
};

const compatibleFolders: Readonly<Record<string, string>> = {
  "sg-1000": "sg1000", msx: "msx1", atarilynx: "lynx", atarijaguar: "jaguar", gameandwatch: "gw",
  amiga: "amiga600", amiga500: "amiga600", "auto-favorites": "favorites", thomson: "to8", prboom: "doom",
};

export class Theme {
  readonly views = new Map<string, ThemeView>();
  readonly subsets: Subset[] = [];
  readonly variables = new Map<string, string>();
  readonly evaluator = new Map<string, Value>();
  readonly paths: string[] = [];
  defaultView = "";
  private subsetDefaults = new Map<string, string>();
  private version = 0;
  private folder: string;
  private elements = new ElementParser(this);

  constructor(readonly context: ThemeContext) {
    this.folder = context.system;
    const perSystem = ThemeFiles.normalize(`${context.root}/${context.system}/theme.xml`);
    this.load(ThemeFiles.exists(perSystem) ? perSystem : ThemeFiles.normalize(`${context.root}/theme.xml`));
  }

  static ratio(width: number, height: number) {
    const ratios = ["16/9", "16/10", "4/3", "21/9", "3/2", "5/4", "1/1", "16/15", "9/16", "10/16", "3/4"];
    const actual = width / height;
    return ratios.reduce((best, ratio) => {
      const [a, b] = ratio.split("/").map(Number);
      const [c, d] = best.split("/").map(Number);
      return Math.abs(a / b - actual) < Math.abs(c / d - actual) ? ratio : best;
    });
  }

  get currentDirectory() {
    return ThemeFiles.parent(this.paths[this.paths.length - 1]);
  }

  get rootDirectory() {
    return ThemeFiles.parent(this.paths[0]);
  }

  get isSmallScreen() {
    return Math.min(this.context.screen.width, this.context.screen.height) < 400;
  }

  view(name: string) {
    return this.views.get(name);
  }

  resolvePlaceholders(text: string) {
    return text.replace(/\$\{([^}]+)\}/g, (_, name: string) => this.variables.get(name) ?? "");
  }

  resolveSystemVariable(path: string) {
    if (!path.includes("$")) return path;
    let result = path.replace("$country", this.context.region).replace("$language", this.context.language);
    if (!result.includes("$system")) return result;
    const direct = result.replace("$system", this.folder);
    const compatible = compatibleFolders[this.folder];
    return !ThemeFiles.exists(direct) && compatible ? result.replace("$system", compatible) : direct;
  }

  evaluate(expression: string) {
    return Expression.evaluate(expression, this.evaluator, path => ThemeFiles.exists(path));
  }

  passesFilters(node: XmlNode) {
    const attributes = node.attributes;
    if (!this.matchesRegion(attributes.region) || !this.matchesLanguage(attributes.lang)) return false;
    if (attributes.if && !this.condition(attributes.if)) return false;
    if (!Theme.flag(attributes.tinyScreen, this.isSmallScreen)) return false;
    if (!Theme.flag(attributes.verticalScreen, this.context.screen.height > this.context.screen.width)) return false;
    if (!Theme.flag(attributes.ifHelpPrompts, this.context.helpPrompts)) return false;
    if (!Theme.flag(attributes.ifCheevos, this.variables.get("system.cheevos") === "true")) return false;
    if (!this.matchesArch(attributes.ifArch, attributes.ifNotArch)) return false;
    return attributes.ifSubset === undefined || this.matchesSubsets(attributes.ifSubset);
  }

  private static flag(attribute: string | undefined, state: boolean) {
    if (attribute === "true") return state;
    if (attribute === "false") return !state;
    return true;
  }

  private condition(expression: string) {
    try {
      const result = Expression.number(this.evaluate(expression));
      return !Number.isNaN(result) && result !== 0;
    } catch (error) {
      console.warn(`es: if "${expression}" is invalid`, error);
      return false;
    }
  }

  private matchesArch(only: string | undefined, not: string | undefined) {
    const list = (value: string) => value.toLowerCase().split(/[,|]/).map(item => item.trim());
    if (only !== undefined && !list(only).includes(this.context.arch)) return false;
    return not === undefined || !list(not).includes(this.context.arch);
  }

  private matchesLanguage(attribute: string | undefined) {
    if (!attribute || attribute.toLowerCase() === "default") return true;
    const language = this.context.language.split("_")[0].toLowerCase();
    return attribute.toLowerCase().split(/[\s,]+/).some(value => value === language || value === this.context.language.toLowerCase());
  }

  private matchesRegion(attribute: string | undefined) {
    if (!attribute || attribute.toLowerCase() === "default") return true;
    const name = attribute.toLowerCase();
    if (!this.subsets.some(subset => subset.subset === "region" && subset.name === name)) {
      this.subsets.push({ subset: "region", name, displayName: name, title: "region", appliesTo: [] });
    }
    return name.split(/[\s,]+/).includes(this.context.region);
  }

  selectedSubset(subset: string) {
    return this.context.subsets[`${this.folder}.${subset}`] ?? this.context.subsets[subset] ?? "";
  }

  private matchesSubsets(attribute: string) {
    for (const clause of attribute.split(",")) {
      const [subset, values] = clause.split(":").map(part => part?.trim());
      if (values === undefined) continue;
      const selected = this.selectedSubset(subset) || this.subsetDefaults.get(subset) || "";
      if (!selected) return true;
      if (!values.split("|").map(value => value.trim()).includes(selected)) return false;
    }
    return true;
  }

  private load(path: string) {
    this.paths.push(path);
    const { context } = this;
    Object.entries(context.variables).forEach(([key, value]) => this.variables.set(key, value));
    const directory = ThemeFiles.parent(path);
    const builtins = { lang: context.language.split("_")[0], "global.language": context.language, currentPath: directory, themePath: directory, region: context.region, root: directory };
    Object.entries(builtins).forEach(([key, value]) => this.variables.set(key, value));
    this.variables.forEach((value, key) => this.evaluator.set(key, Theme.evaluable(key, value)));
    const root = ThemeFiles.document(path)?.children.find(node => node.name === "theme");
    if (!root) throw new Error(`${path}: missing <theme>`);
    this.version = Number.parseFloat(root.children.find(node => node.name === "formatVersion")?.text ?? "") || 0;
    this.parseSubsetDefaults(root);
    this.parseVariables(root);
    this.parseTheme(root);
  }

  private static evaluable(key: string, value: string): Value {
    if (key === "screen.width" || key === "screen.height") return Number.parseFloat(value);
    if (value === "true" || value === "false") return value === "true" ? 1 : 0;
    return value;
  }

  private parseSubsetDefaults(root: XmlNode) {
    for (const node of root.children.filter(child => child.name === "subset")) {
      const name = node.attributes.name;
      if (!name) continue;
      if (!this.passesFilters(node)) {
        if (!this.subsetDefaults.has(name)) this.subsetDefaults.set(name, "undefined");
        continue;
      }
      const first = node.children.find(child => child.name === "include" && this.passesFilters(child) && child.attributes.name);
      if (first) this.subsetDefaults.set(name, first.attributes.name);
    }
  }

  private parseVariables(root: XmlNode) {
    for (const variables of root.children.filter(child => child.name === "variables")) {
      if (this.passesFilters(variables)) variables.children.forEach(node => this.parseVariable(node));
    }
  }

  private parseVariable(node: XmlNode) {
    if (!this.passesFilters(node)) return;
    let key = node.name, value = node.text;
    if (key === "variable" && node.attributes.name && node.attributes.value !== undefined) {
      key = node.attributes.name;
      value = this.resolvePlaceholders(node.attributes.value);
    }
    if (value === "true" || value === "false") {
      this.variables.set(key, value);
      this.evaluator.set(key, value === "true" ? 1 : 0);
      return;
    }
    if (/\$\{|[=<>]/.test(value)) {
      try {
        const result = this.evaluate(value);
        this.evaluator.set(key, result);
        this.variables.set(key, String(result));
        return;
      } catch {
        value = this.resolvePlaceholders(value);
      }
    } else value = this.resolvePlaceholders(value);
    this.variables.set(key, value);
    this.evaluator.set(key, value);
  }

  private parseTheme(root: XmlNode) {
    if (root.attributes.defaultView) this.defaultView = root.attributes.defaultView;
    if (this.version <= 6) {
      const named = (name: string) => root.children.filter(child => child.name === name);
      named("include").forEach(node => this.parseInclude(node));
      named("view").forEach(node => this.parseViewElement(node));
      named("customView").forEach(node => this.parseCustomView(node));
      named("feature").forEach(node => this.parseFeature(node));
      return;
    }
    this.parseSubsetDefaults(root);
    const handlers: Record<string, (node: XmlNode) => void> = {
      include: node => this.parseInclude(node),
      view: node => this.parseViewElement(node),
      customView: node => this.parseCustomView(node),
      subset: node => this.parseSubsetElement(node),
      feature: node => this.parseFeature(node),
    };
    for (const node of root.children) {
      if (this.passesFilters(node)) handlers[node.name]?.(node);
    }
  }

  private parseSubset(node: XmlNode) {
    if (node.attributes.subset === undefined) return true;
    const subset = this.resolvePlaceholders(node.attributes.subset);
    const name = this.resolvePlaceholders(node.attributes.name ?? "");
    if (!subset) return false;
    if (!this.subsets.some(entry => entry.subset === subset && entry.name === name)) {
      const appliesTo = this.resolvePlaceholders(node.attributes.appliesTo ?? "").split(/[\s,]+/).filter(Boolean);
      const title = this.resolvePlaceholders(node.attributes.subSetDisplayName ?? "") || this.variables.get(`subset.${subset}`) || subset;
      this.subsets.push({ subset, name, displayName: this.resolvePlaceholders(node.attributes.displayName ?? "") || name, title, appliesTo });
    }
    const selected = this.selectedSubset(subset);
    const first = this.subsets.find(entry => entry.subset === subset)?.name === name;
    if (name !== selected && (selected || !first)) return false;
    this.variables.set(`subset.${subset}`, name);
    this.evaluator.set(`subset.${subset}`, name);
    return true;
  }

  private parseInclude(node: XmlNode) {
    if (!this.passesFilters(node) || !this.parseSubset(node)) return;
    const relative = this.resolvePlaceholders(node.text);
    if (!relative) return;
    let path = ThemeFiles.resolve(this.resolveSystemVariable(relative), this.currentDirectory);
    if (!ThemeFiles.exists(path) && relative.includes("$") && !relative.includes("${")) {
      const saved = this.folder;
      this.folder = "default";
      path = ThemeFiles.resolve(this.resolveSystemVariable(relative), this.currentDirectory);
      if (!ThemeFiles.exists(path) || this.paths.length !== 1) this.folder = saved;
    }
    if (ThemeFiles.exists(path)) this.appendFile(path);
  }

  private appendFile(path: string) {
    const root = ThemeFiles.document(path)?.children.find(node => node.name === "theme");
    if (!root) return;
    this.paths.push(path);
    this.variables.set("currentPath", ThemeFiles.parent(path));
    this.parseVariables(root);
    this.parseTheme(root);
    this.paths.pop();
    this.variables.set("currentPath", this.currentDirectory);
  }

  private parseFeature(node: XmlNode) {
    const supported = node.attributes.supported;
    if (supported === undefined || !this.passesFilters(node)) return;
    if (supported === "manufacturer" && !this.variables.get("system.manufacturer")) return;
    if (supportedFeatures.has(supported)) node.children.filter(child => child.name === "view").forEach(child => this.parseViewElement(child));
  }

  private parseSubsetElement(root: XmlNode) {
    const name = root.attributes.name ?? "";
    for (const node of root.children.filter(child => child.name === "include")) {
      node.attributes.subset = name;
      if (root.attributes.appliesTo) node.attributes.appliesTo = root.attributes.appliesTo;
      if (root.attributes.displayName) node.attributes.subSetDisplayName = root.attributes.displayName;
      this.parseInclude(node);
    }
  }

  private viewNamed(name: string) {
    let view = this.views.get(name);
    if (!view) {
      view = new ThemeView();
      this.views.set(name, view);
    }
    return view;
  }

  private parseViewElement(node: XmlNode) {
    for (const key of (node.attributes.name ?? "").split(/[\s,]+/).filter(Boolean)) {
      if (!supportedViews.has(key)) continue;
      this.parseView(node, this.viewNamed(key));
      this.views.forEach(view => { if (view.isCustom && view.baseType === key) this.parseView(node, view); });
    }
  }

  private inheritView(view: ThemeView, baseClass: string) {
    const base = this.views.get(baseClass);
    if (!base || view.baseTypes.includes(baseClass)) return;
    view.baseType = baseClass;
    view.baseTypes.push(baseClass);
    if (base.baseType) this.inheritView(view, base.baseType);
    base.elements.forEach((element, key) => view.elements.set(key, element.clone()));
  }

  private parseCustomView(node: XmlNode) {
    const key = node.attributes.name;
    if (!key || !this.passesFilters(node)) return;
    const inherits = node.attributes.inherits ?? "";
    if (key.includes(",") && !inherits) {
      for (const name of key.split(",").map(item => item.trim())) {
        const view = this.views.get(name);
        if (!view) continue;
        if (node.attributes.displayName) view.displayName = this.resolvePlaceholders(node.attributes.displayName);
        this.parseView(node, view);
      }
      return;
    }
    const view = this.viewNamed(key);
    view.displayName = node.attributes.displayName ? this.resolvePlaceholders(node.attributes.displayName) : view.displayName || key;
    view.isCustom = true;
    if (inherits) this.inheritView(view, inherits);
    this.parseView(node, view);
  }

  private parseView(root: XmlNode, view: ThemeView) {
    if (!this.passesFilters(root)) return;
    for (const node of root.children) {
      if (!node.attributes.name || !this.passesFilters(node)) continue;
      if (!this.elements.knows(node.name)) continue;
      for (const key of node.attributes.name.split(/[\s,]+/).filter(Boolean)) {
        let element = view.elements.get(key);
        if (!element) {
          element = new ThemeElement();
          view.elements.set(key, element);
        }
        this.elements.parse(node, element, view);
      }
    }
  }
}
