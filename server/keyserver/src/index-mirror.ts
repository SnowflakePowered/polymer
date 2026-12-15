import { parse } from "smol-toml";

import { MinisignKey } from "./minisign";

type Mirror = { official: string[]; scopes: Record<string, string[]> };

/** The signing keys of polymer-index, mirrored into KV by the scheduled sync. */
export class IndexMirror {
  private static readonly KEY = "index";

  private constructor(private readonly mirror: Mirror) {}

  static async load(env: Env): Promise<IndexMirror | null> {
    const mirror = await env.STORE.get<Mirror>(IndexMirror.KEY, { type: "json", cacheTtl: 300 });
    return mirror ? new IndexMirror(mirror) : null;
  }

  /** The keys that may sign the plugin `id`: its scope's keys, or the official keys for unscoped ids. */
  async keysFor(id: string): Promise<MinisignKey[]> {
    const scope = id.match(/^@([a-z0-9_-]+)\/[a-z0-9_-]+$/)?.[1];
    const texts = scope ? (this.mirror.scopes[scope] ?? []) : /^[a-z0-9_-]+$/.test(id) ? this.mirror.official : [];
    const keys = await Promise.all(texts.map((text) => MinisignKey.parse(text)));
    return keys.filter((key) => key !== null);
  }

  static async sync(env: Env): Promise<IndexMirror> {
    const headers = { "User-Agent": "polymer-keyserver" };
    const tree = await fetch(`https://api.github.com/repos/${env.INDEX_REPO}/git/trees/${env.INDEX_REF}?recursive=1`, {
      headers: { ...headers, Accept: "application/vnd.github+json" },
    });
    if (!tree.ok) throw new Error(`index tree returned ${tree.status}`);
    const { tree: files } = await tree.json<{ tree: { path: string; type: string }[] }>();
    const mirror: Mirror = { official: [], scopes: {} };
    for (const { path } of files.filter((file) => file.type === "blob" && /^repos\/[^/]+\/[^/]+\.toml$/.test(file.path))) {
      const response = await fetch(`https://raw.githubusercontent.com/${env.INDEX_REPO}/${env.INDEX_REF}/${path}`, { headers });
      if (!response.ok) throw new Error(`${path} returned ${response.status}`);
      const entry = parse(await response.text()) as { keys?: string[]; official?: boolean; scopes?: string[] };
      const keys = entry.keys ?? [];
      if (entry.official) mirror.official.push(...keys);
      for (const scope of entry.scopes ?? []) (mirror.scopes[scope] ??= []).push(...keys);
    }
    await env.STORE.put(IndexMirror.KEY, JSON.stringify(mirror));
    console.log(JSON.stringify({ event: "index.sync", official: mirror.official.length, scopes: Object.keys(mirror.scopes).length }));
    return new IndexMirror(mirror);
  }
}
