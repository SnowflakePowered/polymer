import type { Credentials, LoginSession, OnScrape, ScrapeInput, ScrapeResult, UserInfo } from "polymer:api";
import { credentials } from "polymer:credentials";
import { secrets } from "polymer:secrets";

const SOURCE = "ScreenScraper";
const API = "https://api.screenscraper.fr/api2";
const SOFTNAME = "Polymer";

const systems: Readonly<Record<string, number>> = Object.freeze({
  PANASONIC_3DO: 29, ATARI_2600: 26, ATARI_5200: 40, ATARI_7800: 41, ATARI_JAGUAR: 27, ATARI_LYNX: 28,
  BANDAI_WS: 45, BANDAI_WSC: 46, COLECO_CV: 48, MATTEL_INT: 115, GCE_VECTREX: 102,
  MICROSOFT_XBOX: 32, MICROSOFT_X360: 33, MICROSOFT_XBO: 34,
  NEC_TG16: 31, NEC_TGCD: 114, NEC_PCFX: 72,
  NINTENDO_NES: 3, NINTENDO_FDS: 106, NINTENDO_SNES: 4, NINTENDO_N64: 14, NINTENDO_GB: 9, NINTENDO_GBC: 10,
  NINTENDO_GBA: 12, NINTENDO_NDS: 15, NINTENDO_DSI: 15, NINTENDO_3DS: 17, NINTENDO_N3DS: 17, NINTENDO_VB: 11,
  NINTENDO_GCN: 13, NINTENDO_WII: 16, NINTENDO_WIIU: 18, NINTENDO_NSW: 225,
  PHILIPS_CDI: 133, SNK_NGP: 25, SNK_NGPC: 82, SNK_NGCD: 70,
  SEGA_SG1000: 109, SEGA_SMS: 2, SEGA_GG: 21, SEGA_GEN: 1, SEGA_CD: 20, SEGA_32X: 19, SEGA_SAT: 22, SEGA_DC: 23,
  SONY_PSX: 57, SONY_PS2: 58, SONY_PS3: 59, SONY_PS4: 60, SONY_PSP: 61, SONY_PSV: 62,
});

const discSystems = new Set([
  "PANASONIC_3DO", "MICROSOFT_XBOX", "MICROSOFT_X360", "MICROSOFT_XBO", "NEC_TGCD", "NEC_PCFX", "NINTENDO_GCN",
  "NINTENDO_WII", "NINTENDO_WIIU", "PHILIPS_CDI", "SNK_NGCD", "SEGA_CD", "SEGA_SAT", "SEGA_DC",
  "SONY_PSX", "SONY_PS2", "SONY_PS3", "SONY_PS4",
]);

const mediaKeys: Readonly<Record<string, string>> = Object.freeze({
  "box-2D": "media.boxart.front", "box-2D-back": "media.boxart.back", "box-2D-side": "media.boxart.spine",
  "box-texture": "media.boxart.full", "wheel-hd": "media.logo", "wheel": "media.logo", "fanart": "media.background",
  "screenmarquee": "media.banner", "support-2D": "media.label",
});

const regionCodes: Readonly<Record<string, string>> = Object.freeze({
  usa: "us", us: "us", "north america": "us", europe: "eu", eu: "eu", japan: "jp", jp: "jp", world: "wor",
  korea: "kr", australia: "au", france: "fr", germany: "de", spain: "sp", italy: "it", brazil: "br", china: "cn",
});

type Localized = Readonly<{ region?: string; langue?: string; text: string }>;
type Media = Readonly<{ type: string; url: string; region?: string; format?: string }>;
type Game = Readonly<{
  noms?: readonly Localized[];
  synopsis?: readonly Localized[];
  editeur?: Readonly<{ text: string }>;
  dates?: readonly Localized[];
  genres?: readonly Readonly<{ noms?: readonly Localized[] }>[];
  classifications?: readonly Readonly<{ type: string; text: string }>[];
  medias?: readonly Media[];
}>;
type User = Readonly<{ username: string; password: string }>;

class ScreenScraper {
  private async query(endpoint: string, user: User | null, parameters: Record<string, string>): Promise<Response> {
    const response = await this.request(endpoint, user, parameters);
    if (response.status !== 403 || !(await response.clone().text()).includes("développeur")) return response;
    await secrets.invalidate("screenscraper");
    return await this.request(endpoint, user, parameters);
  }

  private async request(endpoint: string, user: User | null, parameters: Record<string, string>): Promise<Response> {
    const developer = await secrets.get("screenscraper");
    if (!developer) throw new Error("the keyserver did not issue ScreenScraper developer credentials");
    const query = new URLSearchParams({ ...developer, softname: SOFTNAME, output: "json", ...parameters });
    if (user) { query.set("ssid", user.username); query.set("sspassword", user.password); }
    return await fetch(`${API}/${endpoint}.php?${query}`).catch(() => { throw new Error(`ScreenScraper ${endpoint} request failed`); });
  }

  private async user(user: User): Promise<Readonly<{ id: string } | { rejected: string }>> {
    const response = await this.query("ssuserInfos", user, {});
    if (!response.ok) {
      const message = await response.text();
      if (response.status === 403 && !message.includes("développeur")) return { rejected: message.slice(0, 200) };
      throw new Error(`ScreenScraper returned ${response.status}: ${message}`);
    }
    const reply = await response.json();
    const account = reply.response?.ssuser;
    if (typeof account?.id === "string" && account.id && account.niveau !== "0") return { id: account.id };
    return { rejected: JSON.stringify({ response: Object.keys(reply.response ?? {}), ssuser: Object.keys(account ?? {}), id: typeof account?.id, niveau: account?.niveau }) };
  }

  async authenticate(captured: Readonly<Record<string, string>>, session: LoginSession): Promise<Credentials> {
    const page = (await session.fetch("https://www.screenscraper.fr/")).text;
    const member = [...page.matchAll(/<td[^>]*class="tablelogin"[^>]*>([\s\S]*?)<\/td>/g)]
      .map(match => /&nbsp;:&nbsp;\s*(\S+)\s*$/.exec(match[1].replace(/<[^>]+>/g, ""))?.[1])
      .find(name => name !== undefined);
    const username = member ?? captured.username;
    const user = await this.user({ username, password: captured.password });
    if ("rejected" in user) throw new Error(`ScreenScraper rejected the login: ${user.rejected}`);
    return { username, secrets: { password: captured.password } };
  }

  async validate(account: Credentials): Promise<boolean> {
    return "id" in await this.user({ username: account.username, password: account.secrets.password });
  }

  private async game(input: ScrapeInput, system: number): Promise<Game | null> {
    const package_ = input.packages[0];
    if (!package_) return null;
    const account = await credentials.get("screenscraper");
    const parameters: Record<string, string> = {
      systemeid: String(system), romtype: "rom", romnom: package_.filename,
      crc: await package_.digest("crc32"), md5: await package_.digest("md5"), sha1: await package_.digest("sha1"),
    };
    if (package_.length !== undefined) parameters.romtaille = String(package_.length);
    if (package_.serial) parameters.serialnum = package_.serial;
    const response = await this.query("jeuInfos", account && { username: account.username, password: account.secrets.password }, parameters);
    if (response.status === 404) return null;
    if (!response.ok) throw new Error(`ScreenScraper returned ${response.status}: ${await response.text()}`);
    return (await response.json()).response?.jeu ?? null;
  }

  private regions(input: ScrapeInput): string[] {
    const requested = ["meta.region", "filename.nointro.region", "filename.tosec.region", "filename.goodtools.region"] as const;
    return requested.flatMap(key => input[key] ?? []).map(({ value }) => value)
      .filter((value): value is string => typeof value === "string")
      .flatMap(value => value.split(/[,;-]/)).map(value => regionCodes[value.trim().toLowerCase()])
      .filter((value): value is string => value !== undefined)
      .concat(["wor", "us", "eu", "ss", "jp"]);
  }

  private pick<T extends { region?: string; langue?: string }>(values: readonly T[] | undefined, preferred: readonly string[]): T | undefined {
    const rank = (value: T) => {
      const index = preferred.indexOf(value.region ?? value.langue ?? "");
      return index < 0 ? preferred.length : index;
    };
    return values?.toSorted((a, b) => rank(a) - rank(b))[0];
  }

  private async media(media: Media, key: string): Promise<ScrapeResult | null> {
    const url = new URL(media.url);
    url.host = new URL(API).host;
    const response = await fetch(url).catch(() => null);
    if (!response) return null;
    const mediaType = response.headers.get("content-type") ?? "";
    if (!response.ok || !mediaType.startsWith("image/")) return null;
    return { key, value: { kind: "inline", mediaType, bytes: Array.from(new Uint8Array(await response.arrayBuffer())) }, source: SOURCE };
  }

  private *metadata(game: Game, regions: readonly string[]): Generator<ScrapeResult> {
    const title = this.pick(game.noms, regions)?.text;
    if (title) yield { key: "meta.title", value: title, source: SOURCE };
    const description = this.pick(game.synopsis, ["en"])?.text;
    if (description) yield { key: "meta.description", value: description, source: SOURCE };
    if (game.editeur?.text) yield { key: "meta.publisher", value: game.editeur.text, source: SOURCE };
    const esrb = game.classifications?.find(rating => rating.type === "ESRB")?.text;
    if (esrb) yield { key: "meta.rating.esrb", value: esrb, source: SOURCE };
    const date = this.pick(game.dates, regions)?.text;
    if (date) yield { key: "meta.releasedate", value: /^\d{4}$/.test(date) ? `${date}-01-01` : date.slice(0, 10), source: SOURCE };
    for (const genre of game.genres ?? []) {
      const name = this.pick(genre.noms, ["en"])?.text;
      if (name) yield { key: "meta.genre", value: name, source: SOURCE };
    }
  }

  async *scrape(input: ScrapeInput): AsyncGenerator<ScrapeResult> {
    const platform = input["package.platform"]?.map(({ value }) => value).find(value => typeof value === "string");
    const system = platform ? systems[platform] : undefined;
    if (!platform || !system) return;
    const game = await this.game(input, system);
    if (!game) return;
    const regions = this.regions(input);
    yield* this.metadata(game, regions);
    const label = discSystems.has(platform) ? "media.label.disc" : "media.label.cart";
    const chosen = new Map<string, Media>();
    for (const type of Object.keys(mediaKeys)) {
      const key = mediaKeys[type] === "media.label" ? label : mediaKeys[type];
      const media = this.pick(game.medias?.filter(media => media.type === type), regions);
      if (media && !chosen.has(key)) chosen.set(key, media);
    }
    for (const [key, media] of chosen) {
      const result = await this.media(media, key);
      if (result) yield result;
    }
  }
}

const scraper = new ScreenScraper();
export const onScrape: OnScrape = scraper.scrape.bind(scraper);
export const onAuthenticate = (_id: string, captured: Readonly<Record<string, string>>, session: LoginSession) => scraper.authenticate(captured, session);
export const onValidate = (_id: string, account: Credentials) => scraper.validate(account);
export const onUserInfo = (_id: string, account: Credentials): UserInfo => ({ username: account.username, avatarUrl: null });
export default { onScrape, onAuthenticate, onValidate, onUserInfo };
