# Achievements

RetroAchievements support has five parts:

* **The `retroachievements` plugin.** It owns the credential and the hardcore setting, and its exports browse the account through the Web API. It uses the `service` plugin class (see [CREDENTIALS.md](CREDENTIALS.md)); there is no achievements-specific class.
* **A relay in the Rust core.** Emulators send their RetroAchievements traffic through it. The relay forwards that traffic unchanged and builds the live session state behind `LaunchInstance.achievements`.
* **Emulator plugins.** They point the emulator at the relay and supply the account.
* **The `retroachievements-scraper` plugin.** It hashes each library game the way rcheevos does and resolves the RetroAchievements game ID during scraping, so games are known before their first launch.
* **Themes.** They browse the account through the plugin's exports, and use `LaunchInstance` for the live session and for popups when an achievement is gained.

There is no `Polymer.achievements` API. Authentication belongs to the credentials plugin alone, and themes show login state and log in or out through `Polymer.credentials`.

Credentials, the login window, and `polymer:credentials` are described in [CREDENTIALS.md](CREDENTIALS.md).

## The `retroachievements` plugin

```toml
[[credentials]]
id = "retroachievements"
display = "RetroAchievements"
login = "https://retroachievements.org/login"
origins = ["https://retroachievements.org"]
fields = { username = "username", password = "password" }
success = "^https://retroachievements\\.org/(?!login)"
stylesheet = "login/retroachievements.css"

[plugin.config.hardcore]
display = "Hardcore mode"
default = false
```

### Authentication

`onAuthenticate` makes two requests:

* The connect API's `login2` request (`r=login2`, the same request rcheevos sends) with the captured password. This returns the token emulators use.
* `/settings`, fetched with the login session, from which it reads the Web API key.

```ts
export async function onAuthenticate(id: string, captured: Readonly<Record<string, string>>, session: LoginSession): Promise<Credentials> {
  const body = new URLSearchParams({ r: "login2", u: captured.username, p: captured.password });
  const login = await (await fetch("https://retroachievements.org/dorequest.php", { method: "POST", body })).json();
  if (!login.Success) throw new Error(login.Error);
  const settings = await session.fetch("https://retroachievements.org/settings");
  if (new URL(settings.url).pathname.startsWith("/login")) throw new Error("session was not established");
  const data = /<script[^>]*data-page="app"[^>]*>([\s\S]*?)<\/script>/.exec(settings.text)?.[1];
  const webApiKey = data && JSON.parse(data).props?.userSettings?.apiKey;
  if (!webApiKey) throw new Error("web API key not found");
  return { username: login.User, secrets: { token: login.Token, webApiKey } };
}
```

`onValidate` repeats `login2` with `t=<token>` and makes one cheap Web API call with the key. If either is rejected, it returns `false`.

### Browsing

Browsing uses the Web API with the user's key, so it covers the whole account, not only games played through Polymer. Themes call the plugin's exports through `Polymer.plugin.get("retroachievements")?.exports`; for a library game's achievements they use `LibraryAchievements` from `@polymer-fe/frontend/achievements`, which checks the sign-in, resolves the launchable's game ID, and calls `game`. If the plugin is missing or the user is signed out, there is no data, and themes hide the UI. The plugin ships its export types as a `.d.ts` for themes.

```ts
export async function user(): Promise<AchievementUser | null>;
export async function recentUnlocks(limit?: number): Promise<readonly AccountUnlock[]>;
export async function game(gameId: number): Promise<AchievementGame | null>;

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
```

| Export | Endpoint |
| --- | --- |
| `user` | `API_GetUserProfile.php?u=<user>` |
| `recentUnlocks` | `API_GetUserRecentAchievements.php?u=<user>&m=<minutes>` |
| `game` | `API_GetGameInfoAndUserProgress.php?g=<gameId>&u=<user>` |

The exports read the account through `credentials.get("retroachievements")`, and return `null` or an empty list when the user is signed out.

All Web API endpoints take the key as `y`. The docs say rate limiting is enabled but give no numbers, so the plugin caches game data in `polymer:database`. Themes refetch `game` after an `achievement` event for that game. Exports never return the token or the key.

Themes get a launchable's game ID from `LibraryLaunchable.retroAchievements` (see [Library](#library)).

## Launch

The host checks for `retroachievements` by ID in `invoke_plugin`, before `QuickResume::prepare`. RetroAchievements is active for a launch when both hold:

* the emulator plugin lists it in `[plugin.credentials].uses`;
* the credential is active.

When it is active:

* The host registers the launch with the relay and adds the relay address to the `onLaunch` arguments:

  ```ts
  retroAchievements: Readonly<{ host: string }> | null   // "http://127.0.0.1:<port>/<launch token>"
  ```

* If the declaring plugin's `hardcore` option is true, the host also:
  * skips `QuickResume::prepare`, so no state is loaded and nothing is saved on quit (`QuickResumeStore::take` is never called, so an existing Quick Resume state survives for a later non-hardcore launch);
  * sets the launch's `save_states` to `None`, so `LaunchInstance.saveStates` is `null` and themes hide save-state UI.

Softcore, meaning logged in with hardcore off, keeps save states and Quick Resume. Hardcore launches have no `quickResumeCache`, so `launch.resumable` is false and themes hide "Suspend game".

The emulator plugin reads the account with `credentials.get("retroachievements")`.

* **Active:** it writes into the emulator's configuration on the virtual filesystem:
  * the username and token;
  * hardcore from `options.hardcore`;
  * the relay address from `retroAchievements.host`;
  * achievements enabled.
* **Not active:** it explicitly disables achievements.

Secrets never go into `argv` or `env`.

| Emulator | Enable / hardcore | Account | Server address |
| --- | --- | --- | --- |
| DuckStation | `[Cheevos] Enabled`, `ChallengeMode` | `[Cheevos] Username`, `Token` (encrypted, see below), `LoginTimestamp` | `[Cheevos] Host` |
| PCSX2 | `[Achievements] Enabled`, `ChallengeMode` | `[Achievements] Username`; `Token` in `inis/secrets.ini` | `[Achievements] Host` |
| Dolphin | `[Achievements] Enabled`, `HardcoreEnabled` | `[Achievements] Username`, `ApiToken` | `[Achievements] HostUrl` |
| PPSSPP | `AchievementsEnable`, `AchievementsChallengeMode` | `AchievementsUserName`; token in `PSP/SYSTEM/ppsspp_retroachievements.dat` | `AchievementsHost` |
| Flycast | `[achievements] Enabled`, `HardcoreMode` | `[achievements] UserName`, `Token` | `[achievements] HostUrl` |
| RetroArch | `cheevos_enable`, `cheevos_hardcore_mode_enable` | `cheevos_username`, `cheevos_token` | `cheevos_custom_host` |

Every emulator passes its server address to rcheevos' `rc_client_set_host`. DuckStation's keys come from its source on GitHub; the others come from the local clones.

### DuckStation token encryption

DuckStation stores `[Cheevos] Token` encrypted, in the same `settings.ini` as its other settings. A raw `login2` token fails to decrypt, so DuckStation logs `Invalid encrypted login token` and asks the user to log in again. The scheme (`GetLoginEncryptionKey` / `EncryptLoginToken` in `src/core/achievements.cpp`) is:

* **Key material.** SHA-256 over the machine key followed by the username. The digest is then hashed with SHA-256 another 100 times.
* **Portable mode.** The machine key is skipped in portable mode. The plugin mounts `/DuckStation/portable.txt`, so the key material is SHA-256 over the username only, again followed by 100 more rounds.
* **Cipher.** AES-128-CBC. Bytes 0–15 of the result are the key and bytes 16–31 are the IV.
* **Encoding.** The token is zero-padded to a 16-byte multiple, not PKCS#7, and the ciphertext is base64-encoded.

Plugins have no WebCrypto, and the host's `digest("sha2")` only hashes files and packages into hex strings, so the DuckStation plugin uses `jsr:@noble/hashes` (`sha256` from `sha2.js`) and `jsr:@noble/ciphers` (`cbc(key, iv, { disablePadding: true })` from `aes.js`, applied after manual zero padding). It writes the result as `Token`, alongside `Username` and the current Unix time as `LoginTimestamp`. The bundled binary contains this code path: it has `Invalid encrypted login token`, `Failed to get machine key`, and `LoginTimestamp`.

## Relay

The relay is a loopback HTTP server in the Rust core, either a module of `polymer-runtime` or a small `polymer-retroachievements` crate. It binds `127.0.0.1` on an ephemeral port and starts with the first launch that needs it.

* **Routing.** `/<launch token>/<path>` is forwarded to `https://retroachievements.org/<path>`. The method, query, body, and headers (including the emulator's `User-Agent`) pass through unchanged, and the response is returned unchanged. An unknown or closed launch token gets `404`. rcheevos appends `/dorequest.php` to the configured host, so the launch token travels as a path prefix.
* **Observation.** The relay decodes `dorequest.php` traffic for its launch into the launch's `AchievementSession`. Decoding never alters forwarding: a format it cannot read only loses session data.

  | Request | Parameters | Response | Used for |
  | --- | --- | --- | --- |
  | `achievementsets` (current rcheevos) or `patch` (older builds) | `g` or `m` | Game `Title`, `ImageIconURL`, `RichPresencePatch`, `Achievements[]` (`ID`, `Title`, `Description`, `Points`, `BadgeName`, `BadgeURL`, `BadgeLockedURL`, `Flags`) | Game and achievement list; cached per game |
  | `startsession` | `g`, `h`, `m` (RetroAchievements hash) | `Unlocks[]`, `HardcoreUnlocks[]` (`ID`, `When`) | Session start, hardcore flag, existing unlocks; records game ID and hash for the launchable |
  | `awardachievement` | `a`, `h`, `o` (seconds since a queued unlock) | `Success`, `Score`, `SoftcoreScore`, `AchievementID`, `AchievementsRemaining` | Unlock events, once the response succeeds |
  | `ping` | `g`, `m` (rich presence text) | — | Rich presence |

* **Secrets.** The relay sees the token in forwarded requests, but never stores or logs it.

## Frontend API

### `LaunchInstance`

Everything tied to a running game lives on `LaunchInstance`, fed by the relay.

```ts
export interface LaunchInstance extends EventTarget {
  // ...existing members
  /** Null until the emulator starts a RetroAchievements session, and for launches without RetroAchievements. */
  readonly achievements: AchievementSession | null;
}

export type AchievementSession = Readonly<{
  game: Readonly<{ id: number; title: string; icon: string; hash: string }>;
  hardcore: boolean;
  achievements: readonly Achievement[];
  /** Latest rich presence text the emulator reported. */
  presence: string | null;
  /** Account score after the latest unlock in this session. */
  score: Readonly<{ hardcore: number; softcore: number }> | null;
}>;

export type AchievementUnlock = Readonly<{
  achievement: Achievement;
  hardcore: boolean;
  /** True when rcheevos submitted a queued unlock after reconnecting. */
  delayed: boolean;
  remaining: number | null;
}>;
```

`Achievement` is the same shape the plugin's `game` export returns, so themes render both with the same code.

| Event | Detail | When |
| --- | --- | --- |
| `achievement` | `AchievementUnlock` | An achievement is gained: the server accepts `awardachievement`, or the polling fallback sees a new unlock |
| `achievementsessionchange` | `AchievementSession \| null` | The session starts, or its achievement list, presence, or score changes |

The session ends with its launch.

Emulator plugins keep the emulator's own notifications enabled, since in-frame notifications remain useful when no theme handles `achievement`.

The relay delivers state changes over the existing JS ↔ Rust messaging, the same way other launch state reaches `LaunchInstance` (`polymer-deno/js`, typed in `packages/frontend/src/polymer.ts`).

### Library

The relay records the game ID and hash from `startsession` on the launchable:

```ts
// LibraryLaunchable
readonly retroAchievements: Readonly<{ gameId: number; hash: string }> | null;
```

Before a launch, the field comes from scraping: the `retroachievements-scraper` plugin yields `retroachievements.hash` and `retroachievements.game` metadata on the package's binary, and the catalog fills `retroAchievements` from them when the relay has recorded nothing. The relay's record wins. The field is `null` when neither knows the game.

#### Hashing

gumshoe ports rcheevos' `rc_hash` as `Package::rc_hash`, which each package type implements with its platform's algorithm, hashing the streams gumshoe opened to identify it. Plugins reach it as a digest algorithm: `package.digest("retroachievements")` identifies the package and hashes it as that package type, and rejects platforms rcheevos does not hash this way and any digest source that is not a package. The scraper sends the hash in the connect API's `r=gameid&m=<hash>` request, which needs no account, and records the game only when the returned `GameID` is non-zero.

| Scheme | Platforms |
| --- | --- |
| MD5 of the first 64 MiB | Atari 2600, Jaguar, ColecoVision, Game Boy / Color / Advance, Game Gear, Master System, SG-1000, Mega Drive, 32X, Intellivision, Odyssey², Neo Geo Pocket / Color, Vectrex, Virtual Boy, WonderSwan / Color, Supervision |
| Header stripped first | Atari 7800, Lynx, NES / Famicom Disk System, PC Engine, SNES |
| Byte order normalized | Nintendo 64 / 64DD |
| Header, code, and icon | Nintendo DS / DSi |
| Boot executable from `SYSTEM.CNF` | PlayStation, PlayStation 2 |
| `PARAM.SFO` and `EBOOT.BIN`, or the whole `.pbp` | PSP |
| Volume and ROM header | Sega CD, Saturn |
| `IP.BIN` and boot executable | Dreamcast |
| Partition header and `main.dol` | GameCube |

Disc images are read from CUE/BIN, GDI, single-file ISO or BIN, CSO, ZSO, and CHD dumps, GameCube and Wii discs from any image `nod` opens (ISO, CISO, GCZ, RVZ, WIA, WBFS, NKit), and WiiWare from WADs. A WBFS drops the disc's unused blocks, which the Wii hash covers, so it does not hash like the ISO it came from. A GDI is read as the cue sheet describing the same track files, and a CHD through gumshoe's CHD filesystem, which presents a CD or GD-ROM CHD as a cue sheet with one bin per track and a DVD CHD as an ISO. 3DS, archives, and anything else gumshoe does not identify are not hashed, so those games stay `null` until a launch.

### Fallback

If an emulator rejects the relay address, its plugin omits the address and the emulator talks to RetroAchievements directly. For that launch, the `retroachievements` plugin polls `API_GetUserRecentAchievements` with the Web API key, and the host fires new unlocks as `achievement` events on that launch's `LaunchInstance`. These popups are delayed by the poll interval, and `LaunchInstance.achievements` stays `null`.

### Unlock logging

Unlocks are also visible in emulator logs when file logging is enabled. This is not used, but is recorded for reference:

| Emulator | Line | Requires |
| --- | --- | --- |
| DuckStation | `Achievement {id} ({title}) for game {gameId} unlocked` | `[Logging] LogToFile` |
| PCSX2 | `Achievements: Achievement %s (%u) for game %u unlocked` | `[Logging] EnableFileLogging` (`logs/emulog.txt`) |
| Dolphin | `Awarding achievement %u: %s` | `Logger.ini` `WriteToFile`, `Verbosity = 4`, ACHIEVEMENTS enabled |
| PPSSPP | `Achievement unlocked: '%s' (%d)` | File logging, Achievements level Info |
| RetroArch | `[RCHEEVOS] Awarding achievement %u: %s` | `log_verbosity`, `log_to_file` |
| Flycast | None in release builds | — |

## Future: Discord Rich Presence

Discord Rich Presence reads the running game from `LaunchInstance`: the game, its start time, and optionally `achievements.presence` as an extra line. It needs no achievements-specific API. Two constraints shape how it can be built:

* **No transport in plugins.** Rich Presence goes through Discord's local IPC pipe (`\\.\pipe\discord-ipc-0`, or a Unix socket on macOS). Plugins have no pipe or socket access. Discord's local WebSocket RPC only accepts approved origins.
* **Fresh workers.** Each export call runs in a fresh worker (`invoke_generic`), and Discord clears the activity when the IPC connection closes.

The workable shape is a host-side connection that a plugin drives:

* A small Rust actor owns the Discord connection.
* Plugins get a narrow host API, such as `setActivity` and `clear`.
* The plugin decides the content.
* Launch start and close reach the plugin through host lifecycle hooks, rather than theme-called exports, so every theme gets presence without wiring it.

## Not yet verified

* That each emulator accepts an `http://127.0.0.1:<port>/<token>` server address, including the path prefix.
* Whether badge requests go through the configured host.
* That RetroAchievements is comfortable with a frontend relaying emulator traffic unchanged. Ask in their developer Discord before shipping.
* DuckStation's base64 variant (`StringUtil::EncodeBase64` was not read), and an encrypted token round trip against the bundled binary.

## Implementation plan

1. **Credentials.** Implement [CREDENTIALS.md](CREDENTIALS.md).
2. **Plugin.** Add `plugins/retroachievements` with:
   * the credential and the `hardcore` option;
   * `onAuthenticate` and `onValidate`;
   * `login/retroachievements.css`;
   * the `user`, `recentUnlocks`, and `game` exports and their `.d.ts`.
3. **Relay.**
   * Add the loopback relay with per-launch tokens.
   * Decode `achievementsets`/`patch`, `startsession`, `awardachievement`, and `ping` into the launch's `AchievementSession`, and cache achievement sets.
   * Record the game ID and hash on the launchable.
4. **Launch gate.**
   * In `invoke_plugin`, add `retroAchievements: { host }`.
   * Apply the hardcore rule (skip `QuickResume::prepare`, clear save states).
   * Register and release the launch token with the launch's lifetime.
5. **Frontend.**
   * Add `LaunchInstance.achievements` and the `achievement` and `achievementsessionchange` events.
   * Add `LibraryLaunchable.retroAchievements`.
   * Add `retroAchievements` to the plugin API types.
6. **Emulator plugins.**
   * Add `uses = ["retroachievements"]` and the configuration above to DuckStation, PCSX2, Dolphin, PPSSPP, Flycast, and RetroArch.
   * Verify each accepts the relay, and use the fallback for any that do not.
7. **Themes.**
   * Add unlock popups from `achievement`.
   * Add an achievements view backed by the plugin's exports. Done for library games in every bundled theme, through `LibraryAchievements`.
   * Hide save-state and Quick Resume UI when `saveStates` is `null`.
8. **Verify.** Log in through `polymer-gui --debug`, then launch a game in each emulator with hardcore on and off. Check that:
   * unlocks raise popups;
   * browsing shows unlock state;
   * save states and Quick Resume are unavailable only in hardcore.
