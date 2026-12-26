import { caches } from "polymer:plugin";
import { connect } from "polymer:database";
import { Job } from "polymer:jobs";
import type { OnPluginLoad, OnScrape, ContentUpdate, ScrapeInput, ScrapeResult } from "polymer:api";
import { ShiragameArchive } from "pkg:archive.ts";
import { ShiragameContent } from "pkg:content.ts";
import { ShiragameMatcher } from "pkg:matching.ts";

class ShiragameScraper {
  readonly content = new ShiragameContent();

  load(): Promise<boolean> {
    return this.content.ready();
  }

  async *check() {
    const ready = await this.content.ready();
    const archive = await ShiragameArchive.latest();
    if (ready && archive.tag === await this.content.tag()) return;
    yield { kind: "contents", id: "database", label: "Shiragame", version: archive.tag, source: archive.tag };
  }

  async update(candidate: ContentUpdate<string>) {
    const archive = new ShiragameArchive(candidate.source);
    await new Job("Updating Shiragame database").run(job => this.content.update(job, archive));
  }

  async *scrape(input: ScrapeInput): AsyncGenerator<ScrapeResult> {
    const generation = await this.content.current();
    if (!generation) throw new Error("Shiragame database is not initialized; refresh plugin contents");
    const db = await connect(caches.download.open(generation.path, { read: false }));
    try {
      yield* new ShiragameMatcher(db, generation.release).scrape(input);
    } finally { await db.close(); }
  }
}

const scraper = new ShiragameScraper();
export const onPluginLoad: OnPluginLoad = scraper.load.bind(scraper);
export const onCheckUpdates = scraper.check.bind(scraper);
export const onFetchUpdate = scraper.update.bind(scraper);
export const onScrape: OnScrape = scraper.scrape.bind(scraper);
export default { onPluginLoad, onCheckUpdates, onFetchUpdate, onScrape };
