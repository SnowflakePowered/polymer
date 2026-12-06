/** Exports themes call through the frontend plugin API. Every export returns null, or an empty list, when the user is signed out. */
export declare function user(): Promise<AchievementUser | null>;
export declare function recentUnlocks(limit?: number): Promise<readonly AccountUnlock[]>;
export declare function game(gameId: number): Promise<AchievementGame | null>;

export type AchievementUser = Readonly<{
  username: string;
  avatarUrl: string;
  points: Readonly<{ hardcore: number; softcore: number }>;
  motto: string;
}>;

export type AccountUnlock = Readonly<{
  achievement: Readonly<{ id: number; title: string; description: string; points: number; badgeUrl: string }>;
  game: Readonly<{ id: number; title: string; icon: string; console: string }>;
  at: string;
  hardcore: boolean;
}>;

export type AchievementGame = Readonly<{
  id: number;
  title: string;
  icon: string;
  console: string;
  achievements: readonly Achievement[];
  completion: Readonly<{ unlocked: number; unlockedHardcore: number; total: number }>;
}>;

export type Achievement = Readonly<{
  id: number;
  title: string;
  description: string;
  points: number;
  badgeUrl: string;
  badgeLockedUrl: string;
  unofficial: boolean;
  unlocked: Readonly<{ at: string; hardcore: boolean }> | null;
}>;
