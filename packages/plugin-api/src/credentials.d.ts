/** Credentials a plugin may read: listed in `[plugin.credentials].uses`, or declared by it. */
export const credentials: Readonly<{
  /**
   * The credential when the plugin may read it, the user has granted access, and the
   * credential is active; otherwise `null`. `options` holds the declaring plugin's
   * user-facing `[plugin.config]` options.
   */
  get(id: string): Promise<Readonly<{
    username: string;
    secrets: Readonly<Record<string, string>>;
    options: Readonly<Record<string, unknown>>;
  }> | null>;
}>;
