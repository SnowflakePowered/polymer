import type { ConfigurationLayoutOption, EmulatorConfiguration, PackageConfiguration } from "@polymer-fe/frontend";
import { emulatorName } from "@polymer-fe/frontend/emulators";
import type { MenuEntry, MenuPage } from "@polymer-fe/theme-shell/menu";
import type { EditorActions } from "./editor";
import type { Tile } from "./library";
import { Settings } from "./settings";

type Popup = MenuPage & { tile: Tile; emulator: true };
type Value = ConfigurationLayoutOption["default"];

export class EmulatorSettings {
  private api = window.Polymer.configuration;
  private launch: string;
  private draft?: PackageConfiguration;
  private writes = Promise.resolve();
  private closed = false;
  private message = "Loading emulators…";

  constructor(private tile: Tile, private actions: EditorActions) {
    this.launch = tile.game!.launchables.find(item => item.uri === tile.selected!.path)!.id;
    this.update(async () => { this.draft = await this.api.describe(this.launch); });
  }

  private update(save: () => Promise<void>) {
    this.writes = this.writes.then(save).then(() => {
      if (!this.closed) this.actions.refresh();
    }).catch(error => {
      this.message = String(error);
      if (!this.closed) this.actions.message("Emulator settings", error);
    });
  }

  page(): Popup {
    const settings = this;
    return { tile: this.tile, emulator: true, title: "Emulator settings",
      get entries() { return settings.entries(); },
      closed: () => { this.closed = true; } };
  }

  private entries(): MenuEntry[] {
    const draft = this.draft;
    if (!draft?.candidates.length) return [{ kind: "action", label: draft ? "No compatible emulator" : this.message, run: this.actions.close }];
    const current = draft.candidates.find(c => c.id === draft.selectedEmulator) ?? draft.candidates[0];
    const choices = Object.fromEntries(draft.candidates.map(c => [c.id, emulatorName(c.id)]));
    const entries = [Settings.choice("Emulator", draft.gameEmulator ?? "", { "": "Platform default", ...choices }, value => {
      this.update(async () => {
        await this.api.select(this.launch, value || null);
        this.draft = await this.api.describe(this.launch);
      });
    })];
    for (const group of current.configuration?.groups ?? []) {
      const options = () => current.configuration?.groups.find(row => row.key === group.key)?.options ?? [];
      if (!group.options.length) continue;
      const field = (option: ConfigurationLayoutOption) => this.field(current, group.key, option);
      entries.push({ kind: "submenu", label: group.title, open: (): Popup => ({
        title: group.title, tile: this.tile, emulator: true,
        get entries() { return options().map(field); },
      }) });
    }
    return entries;
  }

  private field(core: EmulatorConfiguration, group: string, option: ConfigurationLayoutOption): MenuEntry {
    const { key, title, type, min, max } = option;
    const value = core.userConfiguration[group]?.[key] ?? option.default;
    const change = (next: Value) => this.update(async () => {
      const values = core.userConfiguration;
      const updated = { ...values, [group]: { ...values[group], [key]: next } };
      const result = await this.api.configure(this.launch, core.id, updated);
      core.userConfiguration = result?.userConfiguration ?? updated;
      if (result) core.configuration = result.configuration;
    });
    if (type === "bool") return Settings.toggle(title, !!value, change);
    if (type === "select" && option.choices?.length) return Settings.choice(title, String(value),
      Object.fromEntries(option.choices.map(choice => [choice.key, choice.label])), change);
    if ((type === "int" || type === "float") && min !== undefined && max !== undefined && min < max) {
      return { kind: "slider", label: title, min, max, value: Number(value ?? min), step: type === "int" ? 1 : 0.1,
        format: n => String(Number(n.toFixed(2))), change };
    }
    return { kind: "action", label: title + "  ·  " + (value ?? "Default"), run: () =>
      this.actions.input(title, String(value ?? ""), text => {
        if (type !== "int" && type !== "float") return change(text);
        const n = Number(text);
        if (!Number.isFinite(n) || type === "int" && !Number.isInteger(n) || n < (min ?? -Infinity) || n > (max ?? Infinity)) {
          return this.actions.message(title, "Enter a valid number within the allowed range.");
        }
        change(n);
      }) };
  }
}
