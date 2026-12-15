import type { CredentialsApi, UserInfo } from "./polymer";

/** An account's user info, with the credential it came from. */
export type UserProfile = UserInfo & Readonly<{ credential: string }>;

/**
 * The account whose name and avatar themes show. The `user.userInfoProvider` setting, shared by
 * every theme, names the credential; when it is unset or provides nothing, the first signed-in
 * account with user info is shown.
 */
export class UserInfoProvider {
  static readonly KEY = "user.userInfoProvider";
  private static readonly events = new EventTarget();

  constructor(private readonly credentials: CredentialsApi) {}

  async chosen(): Promise<string | null> {
    return await localStorage.getItem(UserInfoProvider.KEY);
  }

  async choose(id: string): Promise<void> {
    await localStorage.setItem(UserInfoProvider.KEY, id);
    UserInfoProvider.events.dispatchEvent(new Event("change"));
  }

  /** Calls `listener` when the setting changes or an account signs in or out; returns the unsubscribe function. */
  onChange(listener: () => void): () => void {
    UserInfoProvider.events.addEventListener("change", listener);
    this.credentials.addEventListener("change", listener);
    return () => {
      UserInfoProvider.events.removeEventListener("change", listener);
      this.credentials.removeEventListener("change", listener);
    };
  }

  /** User info for every signed-in account that provides it, in the order accounts are listed. */
  async available(): Promise<UserProfile[]> {
    const active = this.credentials.list().filter(credential => credential.status === "active");
    const profiles = await Promise.all(active.map(async credential => {
      const info = await this.credentials.userInfo(credential.id).catch(() => null);
      return info && { ...info, credential: credential.id };
    }));
    return profiles.filter(profile => profile !== null);
  }

  /** The profile themes show, or null when no signed-in account provides user info. */
  async current(): Promise<UserProfile | null> {
    const [chosen, profiles] = await Promise.all([this.chosen(), this.available()]);
    return profiles.find(profile => profile.credential === chosen) ?? profiles[0] ?? null;
  }
}
