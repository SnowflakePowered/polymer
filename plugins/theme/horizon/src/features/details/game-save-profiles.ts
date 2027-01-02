import { SaveLibrary, type SaveVolume } from "@polymer-fe/frontend/saves";

const prefix = "polymer.horizon.saveProfile.";

export class GameSaveProfiles {
  private constructor(private platform: string, private kind: "memoryCard" | "saveRepo", private key: string) {}

  static async forGame(platform: string, launchableId: string) {
    const { kind } = await SaveLibrary.capabilities(platform);
    if (kind) return new GameSaveProfiles(platform, kind, prefix + launchableId);
  }

  static async storage(platform: string, launchableId: string) {
    return SaveLibrary.launchStorage(platform, await localStorage.getItem(prefix + launchableId));
  }

  async load() {
    const [volumes, selected] = await Promise.all([SaveLibrary.profiles(), localStorage.getItem(this.key)]);
    const profiles = volumes.filter(v => v.platform === this.platform && v.kind === this.kind);
    return { profiles, selected: selected ?? profiles.at(0)?.id };
  }

  async select(id?: string) {
    if (!id) return localStorage.removeItem(this.key);
    await localStorage.setItem(this.key, id);
  }

  async create(label: string, profiles: SaveVolume[]) {
    if (!profiles.length && label !== "Default") await SaveLibrary.create(this.kind, this.platform, "Default");
    const profile = await SaveLibrary.create(this.kind, this.platform, label);
    await this.select(profile.id);
  }
}
