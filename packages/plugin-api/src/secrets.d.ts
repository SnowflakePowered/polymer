/** Secrets the plugin declares in `[plugin.secrets]`, issued by the secret's keyserver. */
export const secrets: Readonly<{
  /**
   * The secret's fields as placeholders, or `null` when the keyserver did not issue it.
   * Requests to the secret's `hosts` carry the real values in place of the placeholders, in
   * the URL and headers. Response bodies from those hosts carry placeholders in place of the
   * real values.
   */
  get(id: string): Promise<Readonly<Record<string, string>> | null>;
  /** Asks the keyserver for the secret again on the next `get`, after the upstream rejected it. */
  invalidate(id: string): Promise<void>;
}>;
