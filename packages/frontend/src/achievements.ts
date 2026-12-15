import type { Achievement, CredentialsApi, LibraryApi, PluginApi } from "./polymer";

export type GameAchievements = Readonly<{
  id: number;
  title: string;
  icon: string;
  console: string;
  achievements: readonly Achievement[];
  completion: Readonly<{ unlocked: number; unlockedHardcore: number; total: number }>;
}>;

/** The signed-in RetroAchievements account. */
export type AchievementAccount = Readonly<{
  username: string;
  avatarUrl: string;
  points: Readonly<{ hardcore: number; softcore: number }>;
  motto: string;
}>;

/** A library game's RetroAchievements set with the signed-in account's unlocks, through the retroachievements plugin. */
export class LibraryAchievements {
  static readonly CREDENTIAL = "retroachievements";

  constructor(private polymer: Readonly<{ library: LibraryApi; plugin: PluginApi; credentials: CredentialsApi }>) {}

  signedIn(): boolean {
    return this.polymer.credentials.list().some(credential => credential.id === LibraryAchievements.CREDENTIAL && credential.status === "active");
  }

  /** Calls `listener` when the user signs in or out; returns the unsubscribe function. */
  onChange(listener: () => void): () => void {
    this.polymer.credentials.addEventListener("change", listener);
    return () => this.polymer.credentials.removeEventListener("change", listener);
  }

  /** Null when signed out, or when the plugin is missing or cannot reach RetroAchievements. */
  async account(): Promise<AchievementAccount | null> {
    const plugin = this.signedIn() ? this.polymer.plugin.get("retroachievements") : undefined;
    if (!plugin) return null;
    try {
      return await plugin.exports.user() as AchievementAccount | null;
    } catch (error) {
      console.error("RetroAchievements account load failed", error);
      return null;
    }
  }

  /** Null when signed out, when the plugin is missing, or when RetroAchievements does not know the game. */
  async load(path: string): Promise<GameAchievements | null> {
    const plugin = this.signedIn() ? this.polymer.plugin.get("retroachievements") : undefined;
    if (!plugin) return null;
    const gameId = (await this.polymer.library.launchables.find(path))?.retroAchievements?.gameId;
    if (!gameId) return null;
    try {
      return await plugin.exports.game(gameId) as GameAchievements | null;
    } catch (error) {
      console.error("RetroAchievements game load failed", error);
      return null;
    }
  }
}
