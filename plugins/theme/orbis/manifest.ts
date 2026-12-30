import type { XmlNode } from "@polymer-fe/theme-shell/xml";

export const format = { owner: "orbis", index: ".orbis-index.json", preload: ["theme.xml"] };

function child(parent: XmlNode | undefined, name: string) {
  return parent?.children.find(node => node.name.toLowerCase() === name.toLowerCase());
}

function color(parent: XmlNode | undefined, name: string) {
  const hex = child(parent, name)?.text.replace(/^(#|0x)/i, "");
  if (hex && /^(?:[a-f\d]{2})?[a-f\d]{6}$/i.test(hex)) return "#" + hex.slice(-6) + hex.slice(0, -6);
}

export class VitaManifest {
  readonly label?: string;
  readonly version?: string;
  private readonly root: XmlNode;
  private readonly home: XmlNode;
  private readonly info?: XmlNode;

  constructor(source: string, parse: (xml: string) => XmlNode) {
    const start = source.search(/<theme\b/i);
    if (start < 0) throw new Error("Missing PS Vita theme root");
    const root = child(parse(source.slice(start)), "theme");
    const home = child(root, "HomeProperty");
    if (!root || !home) throw new Error("Expected a PS Vita theme.xml file");
    this.root = root;
    this.home = home;
    this.info = child(root, "InfomationProperty") ?? child(root, "InformationProperty");
    const title = child(this.info, "m_title");
    this.label = child(title, "m_default")?.text || title?.children.find(node => node.text)?.text;
    this.version = child(this.info, "m_contentVer")?.text;
  }

  assets(resolve: (name: string) => string | undefined) {
    const { root, home, info } = this;
    const bar = child(root, "InfomationBarProperty") ?? child(root, "InformationBarProperty");
    const image = (parent: XmlNode | undefined, name: string) => {
      const path = child(parent, name)?.text;
      return path && /\.(png|jpe?g|webp)$/i.test(path) ? resolve(path) : undefined;
    };
    const pages = (child(home, "m_bgParam")?.children ?? [])
      .filter(node => node.name.toLowerCase() === "backgroundparam")
      .slice(0, 10)
      .map(node => ({
        image: image(node, "m_imageFilePath"), color: color(node, "m_fontColor"),
        shadow: child(node, "m_fontShadow")?.text !== "0",
      }));
    const track = child(home, "m_bgmFilePath")?.text;
    const music = track && /\.(at3|at9|wav|ogg|mp3)$/i.test(track) ? resolve(track) : undefined;
    const preview = image(info, "m_homePreviewFilePath") ?? pages[0]?.image;
    return {
      pages, music, preview, thumbnail: image(info, "m_packageImageFilePath") ?? preview,
      start: image(info, "m_startPreviewFilePath") ?? image(child(root, "StartScreenProperty"), "m_filePath"),
      contentManager: image(child(home, "m_contentManager"), "m_iconFilePath") ?? image(home, "m_contentManager") ?? resolve("ContentManager.png"),
      settings: image(child(home, "m_settings"), "m_iconFilePath") ?? image(home, "m_settings")
        ?? image(home, "m_settingsIconFilePath") ?? resolve("Settings.png"),
      dot: image(home, "m_basePageFilePath"), currentDot: image(home, "m_curPageFilePath"),
      bar: color(bar, "m_barColor"), indicator: color(bar, "m_indicatorColor"),
      notice: image(bar, "m_noNoticeFilePath"), unread: image(bar, "m_newNoticeFilePath"),
      count: color(bar, "m_noticeFontColor"), glow: color(bar, "m_noticeGlowColor"),
    };
  }
}
