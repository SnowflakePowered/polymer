import { Color } from "@polymer-fe/theme-shell/color";
import { ThemeFiles } from "./files";
import { ThemeElement, type Animation, type PropertyValue, type Storyboard, type ThemeView } from "./model";
import { autoExtraTypes, baseClasses, elementProperties, itemTemplateHosts, type PropertyType } from "./properties";
import type { Theme } from "./theme";
import type { XmlNode } from "./xml";

const filterAttributes = new Set(["extra", "name", "ifSubset", "lang", "region", "verticalScreen", "tinyScreen", "ifHelpPrompts", "ifCheevos", "if"]);
const shaderTypes = new Set(["shader", "screenshader", "menuShader", "fadeShader"]);

export class ElementParser {
  constructor(private theme: Theme) {}

  static isBinding(text: string) {
    return text.includes("{") && text.includes(":") && text.includes("}");
  }

  static pair(text: string): number[] {
    const parts = text.trim().split(/\s+/).map(Number.parseFloat).map(value => Number.isNaN(value) ? 0 : value);
    return parts.length > 1 ? [parts[0], parts[1]] : [parts[0] ?? 0, parts[0] ?? 0];
  }

  static rect(text: string): number[] {
    const parts = text.trim().split(/\s+/).filter(Boolean).map(Number.parseFloat);
    if (parts.length >= 4) return parts.slice(0, 4);
    if (parts.length === 2) return [parts[0], parts[1], parts[0], parts[1]];
    return [parts[0] ?? 0, parts[0] ?? 0, parts[0] ?? 0, parts[0] ?? 0];
  }

  static value(type: PropertyType, text: string): PropertyValue {
    switch (type) {
      case "NORMALIZED_PAIR": return ElementParser.pair(text);
      case "NORMALIZED_RECT": return ElementParser.rect(text);
      case "COLOR": return Color.parse(text);
      case "FLOAT": return Number.parseFloat(text) || 0;
      case "BOOLEAN": return text.trim() === "true" || text.trim() === "1";
      default: return text;
    }
  }

  knows(type: string) {
    return type in elementProperties;
  }

  parse(root: XmlNode, element: ThemeElement, view: ThemeView) {
    const typeMap = elementProperties[root.name] ?? {};
    if (!element.type || root.name !== "control") element.type = root.name;
    this.applyExtra(root, element);
    this.importProperties(root, element, view, typeMap);
    for (const [name, value] of Object.entries(root.attributes)) {
      if (filterAttributes.has(name)) continue;
      const type = typeMap[name] ?? this.baseType(root.name, name);
      if (type) this.process(element, name, value, type);
    }
    for (const node of root.children) {
      if (this.theme.passesFilters(node)) this.parseChild(root, node, element, view, typeMap);
    }
  }

  private applyExtra(root: XmlNode, element: ThemeElement) {
    const extra = root.attributes.extra?.toLowerCase();
    if (extra !== undefined) element.extra = extra === "true" ? 1 : extra === "static" ? 2 : element.extra;
    else if (element.extra === 0 && autoExtraTypes.has(element.type)) element.extra = 1;
  }

  private importProperties(root: XmlNode, element: ThemeElement, view: ThemeView, typeMap: Readonly<Record<string, PropertyType>>) {
    const source = root.attributes.importProperties && view.elements.get(root.attributes.importProperties.toLowerCase());
    if (!source) return;
    source.properties.forEach((value, key) => { if (typeMap[key]) element.properties.set(key, value); });
    source.storyboards.forEach((value, key) => element.storyboards.set(key, value));
  }

  private baseType(type: string, property: string): PropertyType | undefined {
    const base = baseClasses[type];
    if (!base) return undefined;
    return elementProperties[base]?.[property] ?? this.baseType(base, property);
  }

  private parseChild(root: XmlNode, node: XmlNode, element: ThemeElement, view: ThemeView, typeMap: Readonly<Record<string, PropertyType>>) {
    const name = node.name;
    let type: PropertyType | undefined = typeMap[name];
    if (!type && root.name === "control" && element.type !== "control") type = elementProperties[element.type]?.[name];
    if (element.type === "text" && name === "text" && type && node.children.length > 0) type = undefined;
    if (type) {
      this.process(element, name, node.text, type);
      return;
    }
    if (name === "storyboard") this.parseStoryboard(node, element, typeMap);
    else if (element.type === "menuIcons") this.process(element, name, node.text, "PATH");
    else if (shaderTypes.has(element.type)) this.process(element, name, node.text, name === "path" ? "PATH" : "STRING");
    else if (name === "itemTemplate" && itemTemplateHosts.has(root.name)) this.addChild(element, "itemTemplate", "control", node, view, 99);
    else if (name === "shader") this.addShader(element, node, view);
    else if (this.baseType(root.name, name)) this.process(element, name, node.text, this.baseType(root.name, name)!);
    else if (this.knows(name)) this.addChild(element, node.attributes.name ?? name, name, node, view, 1);
  }

  private addChild(element: ThemeElement, key: string, type: string, node: XmlNode, view: ThemeView, extra: number) {
    const child = new ThemeElement();
    child.extra = extra;
    child.type = type;
    element.children.push([key, child]);
    this.parse(type === "control" ? { ...node, name: "control" } : node, child, view);
  }

  private addShader(element: ThemeElement, node: XmlNode, view: ThemeView) {
    if (!node.text) {
      this.addChild(element, "shader", "shader", node, view, 1);
      return;
    }
    const child = new ThemeElement();
    child.extra = 1;
    child.type = "shader";
    element.children.push(["shader", child]);
    this.process(child, "path", node.text, "PATH");
  }

  process(element: ThemeElement, name: string, raw: string, type: PropertyType) {
    let text = this.theme.resolvePlaceholders(raw);
    if (text.includes("$")) text = this.theme.resolveSystemVariable(text);
    if (type === "PATH") {
      this.processPath(element, name, text);
      return;
    }
    if (type !== "NORMALIZED_PAIR" && type !== "NORMALIZED_RECT" && ElementParser.isBinding(text)) {
      element.bindings.set(name, text);
      if (type === "BOOLEAN") element.properties.set(name, true);
      return;
    }
    element.bindings.delete(name);
    element.properties.set(name, ElementParser.value(type, text));
  }

  private processPath(element: ThemeElement, name: string, text: string) {
    if (!text) return;
    if (text.startsWith(":/")) {
      element.properties.set(name, ThemeFiles.resource(text, this.theme.rootDirectory));
      return;
    }
    const path = ThemeFiles.resolve(text, this.theme.currentDirectory);
    if (path.startsWith("{random")) {
      element.bindings.delete(name);
      element.properties.set(name, path);
      return;
    }
    if (path === "none") {
      element.properties.delete(name);
      return;
    }
    if (ElementParser.isBinding(text)) {
      element.bindings.set(name, text);
      element.properties.set(name, text);
      return;
    }
    element.bindings.delete(name);
    if (ThemeFiles.exists(path)) {
      element.properties.set(name, path);
      return;
    }
    if ((text.startsWith(".") || text.startsWith("~")) && this.theme.paths.length > 1) {
      const rootPath = ThemeFiles.resolve(text, this.theme.rootDirectory);
      if (rootPath !== path && ThemeFiles.exists(rootPath)) element.properties.set(name, rootPath);
    }
  }

  private parseStoryboard(node: XmlNode, element: ThemeElement, typeMap: Readonly<Record<string, PropertyType>>) {
    const event = this.theme.resolvePlaceholders(node.attributes.event ?? "");
    if (node.children.length === 0) {
      element.storyboards.delete(event);
      return;
    }
    const storyboard = this.storyboard(node, event, typeMap);
    if (storyboard.animations.length === 0) element.storyboards.delete(event);
    else element.storyboards.set(event, storyboard);
  }

  private storyboard(node: XmlNode, event: string, typeMap: Readonly<Record<string, PropertyType>>): Storyboard {
    const resolve = (text: string | undefined) => this.theme.resolvePlaceholders(text ?? "");
    const repeatText = resolve(node.attributes.repeat);
    const repeatAt = Number.parseInt(resolve(node.attributes.repeatAt ?? node.attributes.repeatat)) || 0;
    const repeat = repeatAt || repeatText === "forever" || repeatText === "infinite" ? 0 : repeatText && repeatText !== "none" ? Number.parseInt(repeatText) || 1 : 1;
    const animations = node.children.filter(child => child.name === "animation").flatMap(child => {
      const animation = this.animation(child, typeMap);
      return animation ? [animation] : [];
    });
    return { event, repeat, repeatAt, animations };
  }

  private animation(node: XmlNode, typeMap: Readonly<Record<string, PropertyType>>): Animation | undefined {
    const property = node.attributes.property;
    if (!property) return undefined;
    const type: PropertyType | undefined = typeMap[property] ?? (property.startsWith("shader.") ? "FLOAT" : undefined);
    if (!type) return undefined;
    const value = (text: string | undefined) => {
      if (text === undefined) return undefined;
      const resolved = this.theme.resolvePlaceholders(text);
      return type === "PATH" ? ThemeFiles.resolve(resolved, this.theme.currentDirectory) : ElementParser.value(type, resolved);
    };
    const attributes = node.attributes;
    const repeat = attributes.repeat === "forever" || attributes.repeat === "infinite" ? 0 : Number.parseInt(attributes.repeat ?? "1") || 1;
    const enabled = attributes.enabled;
    return {
      property, type, from: value(attributes.from), to: value(attributes.to),
      begin: Number.parseInt(attributes.begin ?? "0") || 0,
      duration: Number.parseInt(attributes.duration ?? "0") || 0,
      repeat,
      autoReverse: (attributes.autoReverse ?? attributes.autoreverse) === "true" || (attributes.autoReverse ?? attributes.autoreverse) === "1",
      easing: (attributes.mode ?? attributes.easingMode ?? "linear").toLowerCase(),
      enabled: enabled === undefined || enabled === "true" || enabled === "1",
      enabledExpression: enabled !== undefined && ElementParser.isBinding(enabled) ? enabled : undefined,
    };
  }
}
