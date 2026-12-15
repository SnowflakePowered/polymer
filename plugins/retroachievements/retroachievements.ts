import type { Credentials, LoginSession, UserInfo } from "polymer:api";
import { credentials } from "polymer:credentials";
import type { AccountUnlock, Achievement, AchievementGame, AchievementUser } from "./exports.d.ts";

const SITE = "https://retroachievements.org";
const MEDIA = "https://media.retroachievements.org";

type Connect = Readonly<{ Success: boolean; User?: string; Token?: string; Error?: string }>;

async function connect(parameters: Record<string, string>): Promise<Response> {
  return await fetch(`${SITE}/dorequest.php`, { method: "POST", body: new URLSearchParams(parameters) });
}

export async function onAuthenticate(
  _id: string,
  captured: Readonly<Record<string, string>>,
  session: LoginSession,
): Promise<Credentials> {
  const login: Connect = await (await connect({ r: "login2", u: captured.username, p: captured.password })).json();
  if (!login.Success || !login.User || !login.Token) throw new Error(login.Error ?? "RetroAchievements rejected the login");
  const settings = await session.fetch(`${SITE}/settings`);
  if (new URL(settings.url).pathname.startsWith("/login")) throw new Error("the login session was not established");
  const page = /<script[^>]*data-page="app"[^>]*>([\s\S]*?)<\/script>/.exec(settings.text)?.[1];
  const webApiKey = page && JSON.parse(page).props?.userSettings?.apiKey;
  if (typeof webApiKey !== "string" || !webApiKey) throw new Error("the Web API key was not found");
  return { username: login.User, secrets: { token: login.Token, webApiKey } };
}

export async function onValidate(_id: string, credentials: Credentials): Promise<boolean> {
  const login = await connect({ r: "login2", u: credentials.username, t: credentials.secrets.token });
  if (login.status === 401) return false;
  if (!login.ok) throw new Error(`RetroAchievements returned ${login.status}`);
  if (!(await login.json() as Connect).Success) return false;
  const query = new URLSearchParams({ u: credentials.username, y: credentials.secrets.webApiKey });
  const profile = await fetch(`${SITE}/API/API_GetUserProfile.php?${query}`);
  if (profile.status === 401) return false;
  if (!profile.ok) throw new Error(`RetroAchievements returned ${profile.status}`);
  return true;
}

export async function onUserInfo(_id: string, account: Credentials): Promise<UserInfo | null> {
  const query = new URLSearchParams({ u: account.username, y: account.secrets.webApiKey });
  const response = await fetch(`${SITE}/API/API_GetUserProfile.php?${query}`);
  if (!response.ok) throw new Error(`RetroAchievements returned ${response.status}`);
  const profile: WireProfile = await response.json();
  return { username: profile.User, avatarUrl: media(profile.UserPic) || null };
}

type WireProfile = Readonly<{ User: string; UserPic: string; TotalPoints: number; TotalSoftcorePoints: number; Motto: string }>;
type WireRecent = Readonly<{
  Date: string; HardcoreMode: number; AchievementID: number; Title: string; Description: string; BadgeName: string;
  Points: number; GameTitle: string; GameIcon: string; GameID: number; ConsoleName: string;
}>;
type WireAchievement = Readonly<{
  ID: number; Title: string; Description: string; Points: number; BadgeName: string; Flags?: number;
  DateEarned?: string; DateEarnedHardcore?: string;
}>;
type WireGame = Readonly<{
  ID: number; Title: string; ImageIcon: string; ConsoleName: string; NumAchievements: number;
  NumAwardedToUser: number; NumAwardedToUserHardcore: number; Achievements: Readonly<Record<string, WireAchievement>> | null;
}>;

async function api<T>(endpoint: string, parameters: Record<string, string>): Promise<T | null> {
  const account = await credentials.get("retroachievements");
  if (!account) return null;
  const query = new URLSearchParams({ ...parameters, u: account.username, y: account.secrets.webApiKey });
  const response = await fetch(`${SITE}/API/${endpoint}.php?${query}`);
  if (!response.ok) throw new Error(`RetroAchievements returned ${response.status}`);
  return await response.json() as T;
}

const media = (path: string) => path ? `${MEDIA}${path}` : "";
const badge = (name: string, suffix = "") => `${MEDIA}/Badge/${name}${suffix}.png`;
const timestamp = (date: string) => `${date.replace(" ", "T")}Z`;

export async function user(): Promise<AchievementUser | null> {
  const profile = await api<WireProfile>("API_GetUserProfile", {});
  return profile && {
    username: profile.User,
    avatarUrl: media(profile.UserPic),
    points: { hardcore: profile.TotalPoints, softcore: profile.TotalSoftcorePoints },
    motto: profile.Motto,
  };
}

export async function recentUnlocks(limit = 50): Promise<readonly AccountUnlock[]> {
  const recent = await api<readonly WireRecent[]>("API_GetUserRecentAchievements", { m: String(60 * 24 * 30) });
  return (recent ?? []).slice(0, limit).map(unlock => ({
    achievement: {
      id: unlock.AchievementID,
      title: unlock.Title,
      description: unlock.Description,
      points: unlock.Points,
      badgeUrl: badge(unlock.BadgeName),
    },
    game: { id: unlock.GameID, title: unlock.GameTitle, icon: media(unlock.GameIcon), console: unlock.ConsoleName },
    at: timestamp(unlock.Date),
    hardcore: unlock.HardcoreMode === 1,
  }));
}

export async function game(gameId: number): Promise<AchievementGame | null> {
  if (!Number.isInteger(gameId) || gameId <= 0) throw new RangeError("gameId must be a positive integer");
  const info = await api<WireGame>("API_GetGameInfoAndUserProgress", { g: String(gameId) });
  if (!info) return null;
  const achievements: Achievement[] = Object.values(info.Achievements ?? {}).map(achievement => {
    const earned = achievement.DateEarnedHardcore ?? achievement.DateEarned;
    return {
      id: achievement.ID,
      title: achievement.Title,
      description: achievement.Description,
      points: achievement.Points,
      badgeUrl: badge(achievement.BadgeName),
      badgeLockedUrl: badge(achievement.BadgeName, "_lock"),
      unofficial: achievement.Flags === 5,
      unlocked: earned ? { at: timestamp(earned), hardcore: achievement.DateEarnedHardcore !== undefined } : null,
    };
  });
  return {
    id: info.ID,
    title: info.Title,
    icon: media(info.ImageIcon),
    console: info.ConsoleName,
    achievements,
    completion: { unlocked: info.NumAwardedToUser, unlockedHardcore: info.NumAwardedToUserHardcore, total: info.NumAchievements },
  };
}
