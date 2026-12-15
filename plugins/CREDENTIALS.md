# Credentials

Plugins can declare credentials for external services such as RetroAchievements or ScreenScraper. The user logs in through a host-owned webview showing the service's real login page. The host captures the submitted form. The declaring plugin then turns the captured fields, and requests made with the login session, into stored credentials. Other plugins read those credentials through `polymer:credentials`. Secrets never reach themes or the frontend.

RetroAchievements is the first consumer; see [ACHIEVEMENTS.md](ACHIEVEMENTS.md).

## Declaring credentials

Any plugin may declare one or more `[[credentials]]` entries in `plugin.toml`. A plugin that only provides credentials or service integration, such as `retroachievements`, uses the `service` plugin class instead of the emulator, platform, scraper, or theme classes. IDs are global, so two plugins declaring the same ID is a registry error.

```toml
[[credentials]]
id = "retroachievements"
display = "RetroAchievements"
login = "https://retroachievements.org/login"
origins = ["https://retroachievements.org"]
fields = { username = "username", password = "password" }
success = "^https://retroachievements\\.org/(?!login)"
stylesheet = "login/retroachievements.css"
```

| Key | Meaning |
| --- | --- |
| `login` | Initial URL of the login window. |
| `origins` | Origins the window may navigate to and `session.fetch` may request. |
| `fields` | Captured key → form field `name`. Fields are read from `form.elements`, never by CSS descendant selectors. |
| `success` | Optional regex on the post-submit URL. It only lets the window move on early; it is never proof of success. |
| `stylesheet` | Optional CSS file in the plugin package, applied to pages on `origins`. |

The declaring plugin exports:

```ts
export async function onAuthenticate(
  id: string,
  captured: Readonly<Record<string, string>>,
  session: LoginSession,
): Promise<Credentials>;
export async function onValidate(id: string, credentials: Credentials): Promise<boolean>;
export async function onUserInfo(id: string, credentials: Credentials): Promise<UserInfo | null>;

type Credentials = Readonly<{ username: string; secrets: Readonly<Record<string, string>> }>;
type UserInfo = Readonly<{ username: string; avatarUrl: string | null }>;

interface LoginSession {
  fetch(url: string, init?: Readonly<{
    method?: "GET" | "POST";
    headers?: Readonly<Record<string, string>>;
    body?: string;
  }>): Promise<Readonly<{ status: number; url: string; text: string }>>;
}
```

`onAuthenticate` is the only place raw captured fields and the login session are visible. It must verify the login and throw on failure. A `session.fetch` that lands back on the login page is a reliable failure check. The return value is what gets persisted:

* RetroAchievements keeps its `login2` token and Web API key.
* ScreenScraper keeps the password, because its API requires it.

`onValidate` runs at startup. If it returns `false`, the credential is marked expired. If it throws, the credential's status is left unchanged.

`onUserInfo` is optional. For an active credential it returns the name and avatar that themes show as the user, or `null`. `avatarUrl` must be an http(s) URL or `null`. It must never return secrets, since the result reaches themes.

## Login window

`Polymer.credentials.login(id)` opens a native top-level window owned by `polymer-gui`, next to the inspector window. It uses WebView2 on Windows and WKWebView on macOS. A keyboard is assumed.

* **Ephemeral session.** The window uses WebView2 InPrivate, or a non-persistent `WKWebsiteDataStore`. Nothing survives the window.
* **Navigation lock.** Top-level navigation is limited to `origins`, and new windows are blocked. Subresources are not restricted, because bot checks load from elsewhere: Cloudflare Turnstile loads from `challenges.cloudflare.com` and posts to the site's own `/cdn-cgi/`.
* **Host script.** The host adds a script at document creation (`AddScriptToExecuteOnDocumentCreated`, or a document-start `WKUserScript`), on `origins` only. It:
  * adopts the plugin stylesheet as a constructable `CSSStyleSheet` in `document.adoptedStyleSheets`, so it applies before first paint and the page cannot remove it;
  * listens for `submit` in the capture phase and posts the declared `fields` from `form.elements` over the webview message channel;
  * serves `session.fetch` by running `fetch(url, { credentials: "include", ... })` in the page, then posting status, final URL, and text back.
* **Message checks.** The host rejects messages whose source is outside `origins`, and `session.fetch` URLs outside `origins`.
* **Sequence.** After a captured submit, the host waits for the next page load on `origins`. It then calls `onAuthenticate` with the captured fields and a `LoginSession` bound to the window.
  * If `onAuthenticate` throws, the window stays open, since the site shows its own error.
  * If it succeeds, the host stores the credentials and closes the window, which ends the session.
* **CSS only.** Plugins provide CSS, never script. Stylesheets containing `url(` are rejected at load. Constructable stylesheets already ignore `@import`.

`session.fetch` must run inside the webview. Cloudflare's clearance is bound to the browser that passed the challenge, so requests made from Rust or Deno with copied cookies are expected to be challenged.

## Storage

A `SecretStore` in `polymer-library` uses the `keyring` crate, backed by Windows Credential Manager and macOS Keychain. Each credential is one entry: service `Polymer`, account `credential:<id>`, holding `Credentials` as JSON. Logging out deletes the entry.

Per-plugin grants (plugin ID × credential ID) are kept in the library database.

## Frontend API

```ts
export interface CredentialsApi extends EventTarget {
  list(): readonly Readonly<{
    id: string;
    display: string;
    pluginId: string;
    username: string | null;
    status: "active" | "expired" | "signedOut";
  }>[];
  /** Opens the login window. Rejects if the window is closed before authenticating. */
  login(id: string): Promise<void>;
  logout(id: string): Promise<void>;
  /** Null when the account is not signed in or its plugin does not provide user info. */
  userInfo(id: string): Promise<Readonly<{ username: string; avatarUrl: string | null }> | null>;
}
```

A `change` event fires on any status change. Secrets are never exposed.

Themes show the user's name and avatar from one account, chosen on the Accounts page. The `user.userInfoProvider` key in `localStorage`, shared by every theme, holds its credential ID. When it is unset or that account provides nothing, the first signed-in account with user info is shown. `UserInfoProvider` in `@polymer-fe/frontend/user-info` reads and writes the setting, and `useUserInfo` and `useUserInfoProviders` in `@polymer-fe/solid/settings` wrap it.

## Plugin access

Plugins declare the credentials they use:

```toml
[plugin.credentials]
uses = ["retroachievements"]
```

```ts
import { credentials } from "polymer:credentials";

const ra = await credentials.get("retroachievements");
// Readonly<{ username, secrets, options }> | null
```

`get` returns credentials only when all of the following hold, and `null` otherwise:

* the ID is listed in `uses`;
* the user has granted the plugin access. The host asks once per plugin and credential, in a native dialog, never through theme UI;
* the credential is active.

The declaring plugin may always read its own credentials.

`options` holds the declaring plugin's user-facing `[plugin.config]` options (those with a `display` name), read through `PluginRuntimeHandle::options`. The declaring plugin reads its own options through `polymer:plugin`'s `config`, as before.

Emulator plugins write secrets into configuration files on the virtual filesystem, never into `argv` or `env`. The `onLaunch` result is returned to the frontend, and process arguments are visible to other processes.

## Verified behaviour

These results come from a standalone `wry` driver: WebView2 InPrivate, with the capture script, stylesheet, and in-page fetches injected as described above.

| | RetroAchievements | ScreenScraper |
| --- | --- | --- |
| Bot check | Cloudflare managed challenge, sometimes with Turnstile. Passes without interaction in 2.5–5 s. | None |
| Form | `POST /login`; fields `username`, `password`, `_token`, `_method`, `remember` | `form#login`, `POST index.php?action=login`; fields `loginuser`, `loginpassword` |
| Submit capture | Works | Works, but only through `form.elements`: the markup is malformed and the inputs are not descendants of the form |
| Failed login lands on | `/login` | `index.php?action=login`, so a failure cannot be detected from the URL |
| Successful login lands on | `/` | Not tested |
| Session fetch | `GET /settings` returns 200 HTML with the Inertia page in `<script data-page="app">`; `props.userSettings.apiKey` holds the Web API key | Not needed |

On RetroAchievements, an Inertia request (`X-Inertia: true`) returns the same props as JSON, but only with the current `X-Inertia-Version`. Without it, or with a stale version, it returns 409. A plain page fetch needs one request and no version handshake, so it is the one used.

### Stylesheets

`plugins/retroachievements/login/retroachievements.css` leaves the logo and the sign-in card:

```css
footer { display: none !important; }
```

ScreenScraper's credential (`fields = { username = "loginuser", password = "loginpassword" }`) ships `plugins/screenscraper/login/screenscraper.css`, below. It leaves only the logo and the login box:

```css
html, body { overflow: hidden !important; }
body * { visibility: hidden !important; }
table:has(> tbody > tr > td > a > img[src="images/logohg.png"]) > tbody > tr:nth-child(-n+2),
table:has(> tbody > tr > td > a > img[src="images/logohg.png"]) > tbody > tr:nth-child(-n+2) *,
table:has(> tbody > tr > td > #loginpassword),
table:has(> tbody > tr > td > #loginpassword) * { visibility: visible !important; }
table:has(> tbody > tr > td > a > img[src="images/logohg.png"]) { position: fixed !important; top: 48px; left: 50%; transform: translateX(-50%); }
table:has(> tbody > tr > td > #loginpassword) { position: fixed !important; top: 200px; left: 50%; transform: translateX(-50%); }
```

### Not yet verified

* A successful ScreenScraper login, and the styled page after a failed one.
* WKWebView.

## Implementation plan

1. **Manifest.**
   * Parse `[[credentials]]` and `[plugin.credentials].uses` in `polymer-pluginhost/loading/package`.
   * Validate the `stylesheet` path and reject `url(`.
   * Reject duplicate credential IDs in the registry.
   * Require `onAuthenticate` and `onValidate` exports when credentials are declared.
2. **Secret store.** Add `SecretStore` (`keyring`, Windows and macOS backends) and the grants table to `polymer-library`.
3. **Plugin host.**
   * Add a `polymer:credentials` extension following `keys/` and `firmware/` (bindings, `00_credentials.js`, ops). Its `get` enforces `uses`, the grant, and the status.
   * Add a runtime method that invokes `onAuthenticate` with a `LoginSession` whose `fetch` is routed to the login window, and `onValidate`.
   * Add the types to `packages/plugin-api/src/api.d.ts`.
4. **Login window.**
   * Add a `polymer-gui` window type alongside `inspector/`: `windows.rs` (WebView2) and `macos.rs` (WKWebView).
   * Implement the ephemeral session, the top-level navigation lock, and the document-created script (stylesheet adoption, submit capture, in-page fetch), with source-checked messages.
   * Route captures to `onAuthenticate`, then store the credentials and close the window on success.
5. **Frontend API.**
   * Add `Polymer.credentials` in `polymer-deno/js`, typed in `packages/frontend/src/polymer.ts`.
   * Add the matching provider methods in `polymer-runtime/src/frontend/mod.rs`, following the existing JS ↔ Rust messaging conventions.
   * Run `onValidate` for active credentials at startup.
   * Prompt for per-plugin grants on first `get`, with a host-native dialog.
6. **Themes.** Add a log in / log out control for each credential in each theme's settings.
