import type { OnScrape, ScrapeInput, ScrapeResult } from "polymer:api";

const SOURCE = "RetroAchievements";

type ResolvedHash = Readonly<{ Success: boolean; GameID?: number; Error?: string }>;

class RetroAchievementsScraper {
  async *scrape(input: ScrapeInput): AsyncGenerator<ScrapeResult> {
    const hash = await input.packages[0]?.digest("retroachievements").catch(() => null);
    if (!hash) return;
    yield { key: "retroachievements.hash", value: hash, source: SOURCE };
    const body = new URLSearchParams({ r: "gameid", m: hash });
    const response = await fetch("https://retroachievements.org/dorequest.php", { method: "POST", body });
    if (!response.ok) throw new Error(`RetroAchievements returned ${response.status}`);
    const resolved: ResolvedHash = await response.json();
    if (!resolved.Success) throw new Error(resolved.Error ?? "RetroAchievements could not resolve the hash");
    if (resolved.GameID) yield { key: "retroachievements.game", value: resolved.GameID, source: SOURCE };
  }
}

const scraper = new RetroAchievementsScraper();
export const onScrape: OnScrape = scraper.scrape.bind(scraper);
export default { onScrape };
