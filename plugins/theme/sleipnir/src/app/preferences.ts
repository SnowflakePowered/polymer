import type { ScreenLayout } from "@polymer-fe/theme-shell/game";
import type { ShellPreferences } from "@polymer-fe/theme-shell/shell";

const KEY = "sleipnir.settings";

/** The user's Sleipnir choices, kept in localStorage. */
export class Preferences implements ShellPreferences {
  theme = "";
  volume = 1;
  screens: ScreenLayout = "stacked";
  wiiUScreens: ScreenLayout = "stacked";

  async load() {
    Object.assign(this, JSON.parse(await localStorage.getItem(KEY) ?? "{}") as Partial<Preferences>);
  }

  async save() {
    const { theme, volume, screens, wiiUScreens } = this;
    await localStorage.setItem(KEY, JSON.stringify({ theme, volume, screens, wiiUScreens }));
  }
}
