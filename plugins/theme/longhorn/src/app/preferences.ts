import type { Selection } from "../esde/theme";
import type { ScreenLayout } from "@polymer-fe/theme-shell/game";

const KEY = "es.settings";

/** The user's EmulationStation choices, kept in localStorage. */
export class Preferences {
  theme = "";
  view = "";
  region = "eu";
  volume = 1;
  screens: ScreenLayout = "stacked";
  wiiUScreens: ScreenLayout = "stacked";
  subsets: Record<string, string> = {};
  esde: Record<string, Selection> = {};

  selection(theme: string) {
    return this.esde[theme] ??= {};
  }

  async load() {
    const stored = JSON.parse(await localStorage.getItem(KEY) ?? "{}") as Partial<Preferences>;
    Object.assign(this, stored);
  }

  async save() {
    const { theme, view, region, volume, screens, wiiUScreens, subsets, esde } = this;
    await localStorage.setItem(KEY, JSON.stringify({ theme, view, region, volume, screens, wiiUScreens, subsets, esde }));
  }
}
