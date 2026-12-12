import type { Package } from "./plugins";
import type { Job } from "./jobs";

export interface ScrapingApi extends EventTarget {
  readonly Package: {
    readonly prototype: Package;
    fromPath(path: string, options?: { signal?: AbortSignal }): Promise<Package>;
  };
  readonly dropActive: boolean;
  start(rootBinaryId: string, options?: { triggerBinaryId?: string }): Promise<Job>;
  readonly scrapers: Readonly<{
    list(): Promise<ScraperDescriptor[]>;
  }>;
}

export type ScraperDescriptor = Readonly<{ id: string; version: string; requires: readonly string[]; provides: readonly string[] }>;
