export type CredentialSummary = Readonly<{
  id: string;
  display: string;
  pluginId: string;
  username: string | null;
  status: "active" | "expired" | "signedOut";
}>;

/** External accounts declared by plugins. Secrets are never exposed; `change` fires on any status change. */
export interface CredentialsApi extends EventTarget {
  list(): readonly CredentialSummary[];
  /** Opens the login window. Rejects if the window is closed before authenticating. */
  login(id: string): Promise<void>;
  logout(id: string): Promise<void>;
}
