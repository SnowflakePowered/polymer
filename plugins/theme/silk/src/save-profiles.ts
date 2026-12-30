import type { LibraryLaunchable } from "@polymer-fe/frontend";
import { errorMessage } from "@polymer-fe/frontend/format";
import { BatteryProfile, SaveLibrary, type SaveVolume } from "@polymer-fe/frontend/saves";
import type { MenuEntry } from "@polymer-fe/theme-shell/menu";
import type { EditPage, EditorActions } from "./editor";
import type { Preferences } from "./preferences";

export class SaveProfiles implements EditPage {
  readonly title = "Save profile";
  readonly modal = true;
  readonly detail = true;
  private disposed = false;
  private busy = false;
  private message = "Loading profiles…";
  private error?: string;
  private kind?: "saveRepo" | "memoryCard";
  private profiles: SaveVolume[] = [];
  private batteries: BatteryProfile[] = [];

  constructor(private launch: LibraryLaunchable, private prefs: Preferences, private actions: EditorActions) {
    void this.update(() => this.load());
  }

  closed() { this.disposed = true; }

  private async load() {
    const { platform, parentBinaryId, binaryId } = this.launch;
    const { Storage } = window.Polymer.consolestorage;
    const [game, volumes, saves, cards, battery] = await Promise.all([
      window.Polymer.library.games.get(parentBinaryId ?? binaryId), SaveLibrary.volumes(platform),
      Storage.supports("saveRepo", platform), Storage.supports("memoryCard", platform), Storage.supports("battery", platform),
    ]);
    if (game?.metadata.some(row => row.key === "play.suspended" && row.data.kind === "scalar")) {
      this.message = "Close the suspended game before switching profiles.";
      return;
    }
    this.kind = saves ? "saveRepo" : cards ? "memoryCard" : undefined;
    this.profiles = volumes.filter(volume => volume.platform === platform && volume.kind === this.kind);
    this.batteries = volumes.filter((volume): volume is BatteryProfile => battery && volume.platform === platform && volume.kind === "battery");
    this.message = this.kind || battery ? "" : "This game manages saves automatically.";
  }

  get text() {
    if (this.error || this.message) return this.error || this.message;
    const selected = this.prefs.saveProfiles[this.launch.id];
    if (selected && !this.profiles.some(profile => profile.id === selected)) return "The selected profile is unavailable.";
    if (this.batteries.length) return "Battery saves use the same profile for all games on this system.";
  }

  get entries(): MenuEntry[] {
    const entries: MenuEntry[] = [];
    if (this.kind) {
      const card = this.kind === "memoryCard";
      const selected = this.prefs.saveProfiles[this.launch.id];
      const choices = this.profiles.map(profile => ({ value: profile.id, label: SaveLibrary.profileName(profile) }));
      choices.unshift({ value: "", label: "Automatic" });
      if (selected && !choices.some(choice => choice.value === selected)) {
        choices.unshift({ value: selected, label: "Unavailable" });
      }
      const picker = { kind: "choice" as const, dropdown: true, label: card ? "Memory card" : "Game saves", choices,
        value: selected ?? "", change: (id: string) => this.update(() => this.select(id)) };
      entries.push(picker, this.create(card ? "New memory card" : "New profile", this.kind));
    }
    const active = this.batteries.find(profile => profile.active);
    if (active) {
      const picker = { kind: "choice" as const, dropdown: true, label: "Battery saves",
        choices: this.batteries.map(profile => ({ value: profile.id, label: profile.label })),
        value: active.id,
        change: (id: string) => this.update(async () => {
          const next = this.batteries.find(profile => profile.id === id);
          if (!next) return;
          await BatteryProfile.select(next);
          for (const profile of this.batteries) profile.active = profile === next;
        }) };
      entries.push(picker, this.create("New battery profile", "battery"));
    }
    return entries;
  }

  private create(label: string, kind: SaveVolume["kind"]): MenuEntry {
    return { kind: "action", label, run: () => this.actions.input(label, "", value => this.update(async () => {
      const name = value.trim().normalize("NFC");
      if (!name || [...name].length > 32) throw new Error("Enter a profile name of 1 to 32 characters.");
      if (kind === "battery") await BatteryProfile.create(this.launch.platform, name);
      else {
        if (this.profiles.some(profile => SaveLibrary.profileName(profile).toLowerCase() === name.toLowerCase())) {
          throw new Error("A profile with this name already exists.");
        }
        const profile = await SaveLibrary.create(kind, this.launch.platform, name);
        await this.select(profile.id);
      }
      await this.load();
    })) };
  }

  private async select(id: string) {
    const profiles = this.prefs.saveProfiles;
    const key = this.launch.id;
    const previous = profiles[key];
    if (id) profiles[key] = id;
    else delete profiles[key];
    try { await this.prefs.save(); }
    catch (error) {
      if (previous) profiles[key] = previous;
      else delete profiles[key];
      throw error;
    }
  }

  private async update(change: () => Promise<void>) {
    if (this.busy || this.disposed) return;
    this.busy = true;
    this.error = undefined;
    try { await change(); }
    catch (error) { this.error = errorMessage(error); }
    finally {
      this.busy = false;
      if (!this.disposed) this.actions.refresh();
    }
  }
}
