import { createSignal } from "solid-js";
import { ThemeStorage, type InstalledTheme } from "@polymer-fe/theme-shell/themes";
import { XmlParser } from "@polymer-fe/theme-shell/xml";
import { format, VitaManifest } from "../../manifest";

const selected = "polymer.orbis.theme";
export type CustomTheme = InstalledTheme & ReturnType<VitaManifest["assets"]>;

export class Themes {
  private readonly storage = new ThemeStorage(format);
  private readonly items = createSignal<CustomTheme[]>([]);
  private readonly selection = createSignal<string>();
  private revision = 0;
  readonly available = this.items[0];
  readonly active = () => this.available().find(theme => theme.id === this.selection[0]());

  private static async load(theme: InstalledTheme): Promise<CustomTheme> {
    const storage = new ThemeStorage(format);
    await storage.load(theme);
    const manifest = new VitaManifest(storage.source("theme.xml") ?? "", XmlParser.parse);
    const paths = new Map(Array.from(storage.paths(), path => [path.toLowerCase(), path]));
    const assets = manifest.assets(name => {
      const path = paths.get(storage.normalize(name).toLowerCase());
      if (path && !/[:\\]/.test(path)) return storage.url(path);
    });
    return { ...theme, ...assets };
  }

  mount(fail: (error: unknown) => void) {
    const packages = window.Polymer.plugin.packages;
    const refresh = () => void this.refresh().catch(fail);
    packages.addEventListener("change", refresh);
    refresh();
    return () => {
      this.revision++;
      packages.removeEventListener("change", refresh);
    };
  }

  private async refresh() {
    const revision = ++this.revision;
    const installed = await this.storage.installed();
    const loaded = await Promise.allSettled(installed.map(Themes.load));
    const id = await localStorage.getItem(selected);
    if (revision !== this.revision) return;
    this.items[1](loaded.flatMap(result => result.status === "fulfilled" ? [result.value] : []));
    this.selection[1](id ?? undefined);
    const invalid = loaded.find(result => result.status === "rejected");
    if (invalid) throw invalid.reason;
  }

  page(index: number, overrideFor?: string) {
    const theme = this.active();
    if (!theme?.pages.length || theme.id === overrideFor) return;
    return theme.pages[index % theme.pages.length];
  }

  async apply(theme?: CustomTheme) {
    if (theme) await localStorage.setItem(selected, theme.id);
    else await localStorage.removeItem(selected);
    this.selection[1](theme?.id);
  }
}
