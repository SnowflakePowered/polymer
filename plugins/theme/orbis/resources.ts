import type { OnImportResource, Resource } from "polymer:api";
import { importFiles, resources } from "polymer:resources";

const RECEIPT = ".orbis-theme.json";

class ThemeManifest {
  readonly backgrounds: string[] = [];
  settings = "";
  music = "";
  bar = "";
  id = "";
  title = "";
  version = "";

  static async read(file: File) {
    if (file.size > 1024 * 1024) throw new Error("Vita theme manifest is too large.");
    const { parseXmlStreamFromBytes } = await import("jsr:@std/xml/parse-stream");
    const theme = new ThemeManifest();
    const path: string[] = [];
    let text = "";
    await parseXmlStreamFromBytes(file.stream(), {
      onStartElement(tag: string) { path.push(tag); text = ""; },
      onText(value: string) { text += value; },
      onEndElement(tag: string) {
        if (path[0] === "theme" && text.trim()) theme.property(path, tag, text.trim());
        path.pop();
        text = "";
      },
    });
    if (!theme.backgrounds.length) throw new Error("The selected theme has no home screen backgrounds.");
    return theme;
  }

  private property(path: string[], tag: string, value: string) {
    if (path[1] === "HomeProperty" && path[2] === "m_bgParam" && tag === "m_imageFilePath") {
      if (this.backgrounds.length < 10) this.backgrounds.push(value);
    } else if (path[1] === "HomeProperty" && tag === "m_bgmFilePath") {
      this.music = value;
    } else if (path[1] === "InfomationProperty") {
      if (tag === "m_contentId") this.id = value;
      if (tag === "m_contentVer") this.version = value;
      if (path.includes("m_title") && (!this.title || tag === "m_default")) this.title = value;
    } else if (path[1] === "InfomationBarProperty" && tag === "m_barColor") {
      const color = value.replace(/^(#|0x)/i, "");
      if (/^[\da-f]{6}([\da-f]{2})?$/i.test(color)) this.bar = "#" + color.slice(-6) + color.slice(0, -6);
    } else if (/^m_settings?(IconFilePath)?$/i.test(tag)) this.settings = value;
  }
}

export const onImportResource: OnImportResource = async (source, { directory, name }) => {
  const files = await importFiles(source);
  const manifest = files.get("theme.xml");
  if (!manifest) throw new Error("Expected a PS Vita theme package.");
  const theme = await ThemeManifest.read(await manifest.getFile());
  const id = (theme.id || name.replace(/\.pkg$/i, "")).toLowerCase().replace(/[^a-z0-9_-]+/g, "-").slice(0, 160);
  const copy = async (path: string, target: string) => {
    const handle = files.get(path.replace(/^\.\//, ""));
    if (!handle || (target.endsWith(".png") && !/\.png$/i.test(path))) throw new Error("Missing Vita theme asset: " + path);
    const file = await handle.getFile();
    await file.stream().pipeTo(directory.open(target, { read: false, write: true }).writable!);
  };
  for (const [index, path] of theme.backgrounds.entries()) await copy(path, "home-" + index + ".png");
  const settings = theme.settings || (files.has("Settings.png") ? "Settings.png" : "");
  if (settings) await copy(settings, "settings.png");
  const requested = theme.music.replace(/^\.\//, "").toLowerCase();
  const track = requested && [...files.keys()].find(path => path.toLowerCase() === requested);
  const format = track && /\.(at3|at9|wav|ogg|mp3)$/i.exec(track)?.[1].toLowerCase();
  const music = format ? "music." + format : undefined;
  if (music && track) await copy(track, music);
  const item = {
    id, label: theme.title || name.replace(/\.pkg$/i, ""), version: theme.version || "Local",
    category: "Vita themes", managed: false as const,
    metadata: { music, pages: theme.backgrounds.length, bar: theme.bar, settings: !!settings },
  };
  const writer = directory.open(RECEIPT, { read: false, write: true }).writable!.getWriter();
  await writer.write(JSON.stringify(item));
  await writer.close();
  return item;
};

export async function* onListResources(): AsyncGenerator<Resource> {
  for await (const entry of resources) {
    if (entry.kind !== "directory" || entry.name.startsWith(".")) continue;
    try {
      const receipt = resources.directory(entry.name).open(RECEIPT, { read: false });
      const item = JSON.parse(await receipt.text());
      if (item.id === entry.name && item.metadata?.pages > 0 && item.metadata.pages <= 10) yield item;
    } catch { continue; }
  }
}

export async function* onCheckUpdates() {}
