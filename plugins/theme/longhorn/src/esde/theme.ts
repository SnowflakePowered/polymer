import { Color } from "@polymer-fe/theme-shell/color";
import { ThemeFiles } from "../theme/files";
import { ThemeElement, ThemeView, type PropertyValue } from "../theme/model";
import type { XmlNode } from "../theme/xml";
import { aspectRatios, esdeElements, fontSizes, qualifiedProperties, type EsdePropertyType } from "./properties";

export type Choice = { name: string; labels: Readonly<Record<string, string>>; selectable: boolean };
export type Override = { trigger: string; mediaTypes: string[]; variant: string };
export type Variant = Choice & { overrides: Override[] };
export type Selection = { variant?: string; colorScheme?: string; fontSize?: string; aspectRatio?: string; language?: string; selectionContrast?: string };

export type EsdeContext = {
  root: string;
  system: string;
  variables: Readonly<Record<string, string>>;
  selection: Selection;
  screen: { width: number; height: number };
  locale: string;
  trigger?: string;
};

const named = (root: XmlNode, name: string) => root.children.filter(node => node.name === name);
const names = (text: string | undefined) => (text ?? "").split(/[\s,]+/).filter(Boolean);

/** What an ES-DE theme declares in capabilities.xml. */
export class Capabilities {
  name = "";
  readonly variants: Variant[] = [];
  readonly colorSchemes: Choice[] = [];
  readonly fontSizes: string[] = [];
  readonly aspectRatios: string[] = [];
  readonly languages: string[] = [];
  readonly transitions: string[] = [];

  private constructor(root: XmlNode) {
    this.name = named(root, "themeName")[0]?.text ?? "";
    const choice = (node: XmlNode): Choice => ({
      name: node.attributes.name ?? "",
      labels: Object.fromEntries(named(node, "label").map(label => [label.attributes.language ?? "", label.text])),
      selectable: named(node, "selectable")[0]?.text !== "false",
    });
    for (const node of named(root, "variant")) {
      const overrides = named(node, "override").map(override => ({
        trigger: named(override, "trigger")[0]?.text ?? "",
        mediaTypes: names(named(override, "mediaType")[0]?.text),
        variant: named(override, "useVariant")[0]?.text ?? "",
      }));
      this.variants.push({ ...choice(node), overrides });
    }
    this.colorSchemes.push(...named(root, "colorScheme").map(choice));
    const declared = new Set(named(root, "fontSize").map(node => node.text));
    this.fontSizes.push(...fontSizes.filter(size => declared.has(size)));
    this.aspectRatios.push(...new Set(named(root, "aspectRatio").map(node => node.text)));
    this.languages.push(...new Set(named(root, "language").map(node => node.text)));
    this.transitions.push(...named(root, "transitions").map(node => node.attributes.name ?? ""));
  }

  static of(root: string) {
    const document = ThemeFiles.document(ThemeFiles.normalize(`${root}/capabilities.xml`));
    return new Capabilities(document?.children.find(node => node.name === "themeCapabilities") ?? { name: "", attributes: {}, children: [], text: "", parent: null });
  }

  static label(choice: Choice, language: string) {
    return choice.labels[language] ?? choice.labels.en_US ?? choice.labels[""] ?? choice.name;
  }

  aspectRatio(selected: string | undefined, screen: { width: number; height: number }) {
    if (!this.aspectRatios.length) return "";
    if (selected && this.aspectRatios.includes(selected)) return selected;
    const actual = screen.width / screen.height;
    let best = this.aspectRatios[0], difference = Infinity;
    for (const ratio of this.aspectRatios) {
      const value = aspectRatios[ratio];
      if (value !== undefined && Math.abs(value - actual) < difference) [best, difference] = [ratio, Math.abs(value - actual)];
    }
    return best;
  }

  language(selected: string | undefined, locale: string) {
    if (!this.languages.length) return "";
    const wanted = selected && this.languages.includes(selected) ? selected : locale;
    if (this.languages.includes(wanted)) return wanted;
    return this.languages.find(language => language.slice(0, 2) === wanted.slice(0, 2)) ?? "en_US";
  }
}

/** An ES-DE theme loaded for one system, following ES-DE's ThemeData::loadFile. */
export class EsdeTheme {
  readonly views = new Map<string, ThemeView>();
  readonly variables = new Map<string, string>();
  readonly variant: string;
  readonly colorScheme: string;
  readonly fontSize: string;
  readonly aspectRatio: string;
  readonly language: string;
  private override = "";
  private paths: string[] = [];

  constructor(readonly capabilities: Capabilities, readonly context: EsdeContext) {
    const { selection } = context;
    const pick = (list: readonly string[], value: string | undefined) => value && list.includes(value) ? value : list[0] ?? "";
    this.variant = pick(capabilities.variants.map(variant => variant.name), selection.variant);
    this.colorScheme = pick(capabilities.colorSchemes.map(scheme => scheme.name), selection.colorScheme);
    this.fontSize = pick(capabilities.fontSizes, selection.fontSize);
    this.aspectRatio = capabilities.aspectRatio(selection.aspectRatio, context.screen);
    this.language = capabilities.language(selection.language, context.locale);
    const override = capabilities.variants.find(variant => variant.name === this.variant)?.overrides.find(item => item.trigger === context.trigger);
    this.override = override?.variant ?? "";
    Object.entries(context.variables).forEach(([key, value]) => this.variables.set(key, value));
    const perSystem = ThemeFiles.normalize(`${context.root}/${context.system}/theme.xml`);
    this.load(ThemeFiles.exists(perSystem) ? perSystem : ThemeFiles.normalize(`${context.root}/theme.xml`));
  }

  view(name: string) {
    return this.views.get(name);
  }

  private get directory() {
    return ThemeFiles.parent(this.paths[this.paths.length - 1]);
  }

  private resolve(text: string) {
    return text.replace(/\$\{([^}]*)\}/g, (_, name: string) => this.variables.get(name) ?? "");
  }

  private load(path: string) {
    const root = ThemeFiles.document(path)?.children.find(node => node.name === "theme");
    if (!root) throw new Error(`${path}: missing <theme>`);
    this.paths.push(path);
    this.parseFile(root);
  }

  private parseFile(root: XmlNode) {
    this.parseVariables(root);
    this.parseBlocks(root, "colorScheme", this.colorScheme);
    this.parseBlocks(root, "fontSize", this.fontSize);
    this.parseBlocks(root, "language", this.language);
    this.parseIncludes(root);
    this.parseViews(root);
    this.parseVariants(root);
    this.parseAspectRatios(root);
  }

  private parseVariables(root: XmlNode) {
    for (const variables of named(root, "variables")) {
      for (const node of variables.children) {
        const value = this.resolve(node.text);
        if (value) this.variables.set(node.name, value);
      }
    }
  }

  private parseBlocks(root: XmlNode, tag: string, selected: string) {
    for (const node of named(root, tag)) {
      if (!selected || !names(node.attributes.name).includes(selected)) continue;
      this.parseVariables(node);
      this.parseIncludes(node);
    }
  }

  private parseIncludes(root: XmlNode) {
    for (const node of named(root, "include")) {
      const relative = this.resolve(node.text);
      const path = ThemeFiles.resolve(relative, this.directory);
      const theme = ThemeFiles.exists(path) ? ThemeFiles.document(path)?.children.find(child => child.name === "theme") : undefined;
      if (!theme) {
        if (relative === node.text) console.warn(`esde: include "${relative}" not found`);
        continue;
      }
      this.paths.push(path);
      this.parseFile(theme);
      this.paths.pop();
    }
  }

  private parseVariants(root: XmlNode) {
    if (!this.variant) return;
    const active = this.override || this.variant;
    for (const node of named(root, "variant")) {
      if (!names(node.attributes.name).some(name => name === active || name === "all")) continue;
      this.parseVariables(node);
      this.parseBlocks(node, "colorScheme", this.colorScheme);
      this.parseBlocks(node, "fontSize", this.fontSize);
      this.parseBlocks(node, "language", this.language);
      this.parseIncludes(node);
      this.parseViews(node);
      this.parseAspectRatios(node);
    }
  }

  private parseAspectRatios(root: XmlNode) {
    if (!this.aspectRatio) return;
    for (const node of named(root, "aspectRatio")) {
      if (!names(node.attributes.name).includes(this.aspectRatio)) continue;
      this.parseVariables(node);
      this.parseBlocks(node, "colorScheme", this.colorScheme);
      this.parseBlocks(node, "fontSize", this.fontSize);
      this.parseBlocks(node, "language", this.language);
      this.parseIncludes(node);
      this.parseViews(node);
    }
  }

  private parseViews(root: XmlNode) {
    for (const node of named(root, "view")) {
      for (const name of names(node.attributes.name)) {
        let view = this.views.get(name);
        if (!view) this.views.set(name, view = new ThemeView());
        this.parseView(node, view);
      }
    }
  }

  private parseView(root: XmlNode, view: ThemeView) {
    for (const node of root.children) {
      const types = esdeElements[node.name];
      if (!types) continue;
      for (const name of names(node.attributes.name)) {
        const key = `${node.name}_${name}`;
        let element = view.elements.get(key);
        if (!element) view.elements.set(key, element = new ThemeElement());
        element.type = node.name;
        if (node.name === "textlist") element.properties.set("enhanceContrast", this.context.selection.selectionContrast === "enhanced");
        this.parseElement(node, types, element);
      }
    }
  }

  private parseElement(root: XmlNode, types: Readonly<Record<string, EsdePropertyType>>, element: ThemeElement) {
    for (const node of root.children) {
      const type = types[node.name];
      const text = this.resolve(node.text);
      if (!type || !text || text === "\b") continue;
      const attribute = qualifiedProperties[element.type]?.[node.name];
      const key = attribute ? `${attribute}_${node.attributes[attribute] ?? ""}` : node.name;
      element.properties.set(key, this.value(type, text));
    }
  }

  private value(type: EsdePropertyType, text: string): PropertyValue {
    switch (type) {
      case "NORMALIZED_PAIR": {
        const [x, y] = text.trim().split(/\s+/).map(Number.parseFloat);
        return [x || 0, y || 0];
      }
      case "PATH":
        return text.startsWith(":/") ? `theme:///esde-resources/${text.slice(2)}` : ThemeFiles.resolve(text, this.directory);
      case "COLOR":
        return Color.parse(text);
      case "BOOLEAN":
        return /^[1tTyY]/.test(text);
      case "FLOAT":
      case "UNSIGNED_INTEGER":
        return Number.parseFloat(text) || 0;
      default:
        return text;
    }
  }
}
