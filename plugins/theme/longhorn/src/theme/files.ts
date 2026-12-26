import { ThemeStorage, type InstalledTheme } from "@polymer-fe/theme-shell/themes";
import { XmlParser, type XmlNode } from "./xml";

/** The files of the EmulationStation theme set being rendered, with its XML parsed on demand. */
class EsThemeFiles extends ThemeStorage {
  private documents = new Map<string, XmlNode>();

  get root() {
    return "";
  }

  get esde() {
    return this.exists("capabilities.xml");
  }

  unload() {
    super.unload();
    this.documents.clear();
  }

  async load(theme: InstalledTheme) {
    await super.load(theme);
    this.documents.clear();
  }

  document(path: string) {
    let document = this.documents.get(path);
    const source = this.source(path);
    if (!document && source !== undefined) {
      document = XmlParser.parse(source);
      this.documents.set(path, document);
    }
    return document;
  }

  resource(path: string, themeRoot: string) {
    const name = path.slice(2);
    const themed = this.normalize(`${themeRoot}/resources/${name}`);
    return this.exists(themed) ? themed : `theme:///resources/${name}`;
  }
}

export const ThemeFiles = new EsThemeFiles({
  owner: "longhorn", index: ".longhorn-index.json",
  markers: ["capabilities.xml", "theme.xml"],
  invalid: "This is not an EmulationStation theme: it has no theme.xml.",
  preload: [".xml"],
});
