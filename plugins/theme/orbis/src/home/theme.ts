import { createSignal } from "solid-js";

const KEY = "polymer.orbis.vitaTheme";
type Choice = { value: string; label: string; backgrounds: string[]; settings?: string; music?: string; bar?: string };

export class VitaThemes {
  private readonly items = createSignal<Choice[]>([]);
  private readonly selected = createSignal("");
  readonly choices = this.items[0];
  readonly current = () => this.choices().find(item => item.value === this.selected[0]());
  private revision = 0;

  constructor(private fail: (error: unknown) => void) {}

  mount() {
    const packages = window.Polymer.plugin.packages;
    const refresh = () => void this.refresh().catch(this.fail);
    packages.addEventListener("change", refresh);
    refresh();
    return () => packages.removeEventListener("change", refresh);
  }

  private async refresh() {
    const revision = ++this.revision;
    const rows = await window.Polymer.plugin.packages.list({ owner: "orbis" });
    const saved = await localStorage.getItem(KEY);
    if (revision !== this.revision) return;
    this.items[1](rows.flatMap(item => {
      if (!item.installed || !item.resourceId || !item.metadata) return [];
      const { pages, settings, music, bar } = item.metadata as { music?: string; pages: number; settings: boolean; bar: string };
      const root = "theme-data:///" + encodeURIComponent(item.resourceId) + "/";
      return [{
        value: item.resourceId, label: item.name, bar: bar || undefined,
        music: music ? root + music : undefined,
        settings: settings ? root + "settings.png" : undefined,
        backgrounds: Array.from({ length: pages }, (_, index) => root + "home-" + index + ".png"),
      }];
    }));
    this.selected[1](saved ?? "");
  }

  async choose(id: string) {
    await localStorage.setItem(KEY, id);
    this.selected[1](id);
  }

  background(index: number) {
    const images = this.current()?.backgrounds;
    return images?.[index % images.length];
  }
}
