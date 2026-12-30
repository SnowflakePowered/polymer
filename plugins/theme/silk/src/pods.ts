import type { Tile } from "./library";

const descriptions: Record<string, string> = {
  silk: "Browse community themes, preview their artwork and download matching asset packs. Manage installed themes and updates.",
  flutter: "Find games in your library by title.",
  leaflet: "Create collections, organize games and manage the folders on Home.",
  log: "Return to games you’ve played recently.",
  picnic: "Browse every game in your library across all platforms.",
  amber: "Manage saved games and installed titles across your consoles.",
  settings: "Personalize your home screen, adjust the grid and dock, and manage your library and controllers.",
};

const pictures = import.meta.glob<string>("./ui/*.png", { eager: true, import: "default", query: "?url" });

export class Pods {
  static readonly items = [
    ["silk", "Themes"], ["flutter", "Search"], ["leaflet", "Folders"],
    ["log", "Recently played"], ["picnic", "All games"], ["settings", "Settings"], ["amber", "Data management"],
  ] as const;

  static tiles(): Tile[] {
    return this.items.map(([name, title]) => ({
      id: "pod:" + name, title, symbol: name, subtitle: "Pods", description: descriptions[name], art: pictures["./ui/" + name + ".png"],
      plays: 0, seconds: 0, last: 0, added: 0,
    }));
  }
}
