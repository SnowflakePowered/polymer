import type { LaunchDownload } from "@polymer-fe/frontend/launch";
import { Meter } from "./activity";
import type { InputAction, NavigationRouter } from "@polymer-fe/frontend/navigation";
import type { Job } from "@polymer-fe/frontend";
import { LibraryAchievements } from "@polymer-fe/frontend/achievements";
import { Overlay, type MenuStyle, type ShellScreen } from "@polymer-fe/theme-shell/menu";
import type { Cocoon } from "./theme";
import type { Tile } from "./library";
import { Glyph } from "./glyph";
import "./panels.css";

export type PanelHost = {
  screen: ShellScreen; style: MenuStyle; router: NavigationRouter; host: HTMLElement; theme: Cocoon;
  closed(): void;
};

export abstract class Panel extends Overlay {
  constructor(protected context: PanelHost, name: string) {
    super(context.screen, context.style, context.router, context.host, context.closed);
    this.node.className = "silk-menu " + name;
    this.node.style.cssText = "font-size:" + Math.min(this.screen.width / 640, this.screen.height / 360) + "px";
    context.theme.apply(this.node);
  }

  protected element(name: string, text = "", run?: () => void) {
    const node = document.createElement("div");
    node.className = name;
    node.textContent = text;
    if (run) node.addEventListener("click", run);
    return node;
  }

  protected picture(url: string) {
    const image = document.createElement("img");
    image.setAttribute("src", url);
    return image;
  }

  protected back() {
    const back = this.element("return", "", () => this.close());
    back.append(Glyph.hint("B"), Glyph.icon("back"));
    return back;
  }
}

export class LaunchProgress extends Panel {
  private meter = this.element("launch-meter");
  private title = this.element("primary");
  private icon = this.element("launch-icon");
  private source?: string | null;

  constructor(context: PanelHost) {
    super({ ...context, closed: () => {} }, "launch-progress");
    const card = this.element("launch-card");
    const details = this.element("launch-details");
    details.append(this.title, this.meter);
    card.append(this.icon, details);
    this.node.append(card);
  }

  update(progress: LaunchDownload) {
    if (this.source !== progress.icon) {
      this.source = progress.icon;
      const fallback = Glyph.icon("download", this.context.theme);
      const image = progress.icon && this.picture(progress.icon);
      if (image) image.addEventListener("error", () => { if (image.isConnected) this.icon.replaceChildren(fallback); });
      this.icon.replaceChildren(image || fallback);
    }
    this.title.textContent = progress.name;
    const message = { preparing: "Preparing emulator", downloading: "Downloading emulator", extracting: "Extracting emulator" };
    Meter.draw(this.meter, { message: message[progress.stage], completed: progress.percent, total: progress.percent === null ? null : 100 });
  }

  protected handle() { return true; }
}

const tabs = ["", "Info", "Gallery", "Achievements", "Activity"];
const icons = ["grid", "info", "wallpaper", "star_outline", "clock"];

export class Info extends Panel {
  private tab = 0;
  private achievements = "No achievements available";
  private gallery: string[];
  private image = 0;

  constructor(context: PanelHost, private tile: Tile, private icon: HTMLElement, private launch: () => void) {
    super(context, "info-view");
    this.gallery = [...new Set([tile.hero, tile.art, tile.logo].filter((src): src is string => !!src))];
    this.render();
    if (tile.selected) void new LibraryAchievements(window.Polymer).load(tile.selected.path).then(set => {
      if (!set || !this.node.isConnected) return;
      this.achievements = set.completion.unlocked + " of " + set.completion.total + " unlocked";
      if (this.tab === 3) this.render();
    }).catch(() => {});
  }

  private select(index: number) {
    this.tab = (index + tabs.length) % tabs.length;
    this.screen.feedback?.("navigate");
    this.render();
  }

  private play() {
    this.close();
    this.launch();
  }

  protected handle(action: InputAction) {
    if (["back", "details", "pause"].includes(action.type)) this.close();
    else if (action.type === "activate") this.play();
    else if (action.type === "previous" || action.direction === "left") this.select(this.tab - 1);
    else if (action.type === "next" || action.direction === "right") this.select(this.tab + 1);
    else if (this.tab === 2 && this.gallery.length) this.cycle(action.direction === "up" ? -1 : 1);
    return true;
  }

  private cycle(delta: number) {
    this.image = (this.image + this.gallery.length + delta) % this.gallery.length;
    this.render();
  }

  private render() {
    const tile = this.tile;
    const hero = this.element("info-hero");
    const image = this.tab === 2 ? this.gallery[this.image] : tile.hero;
    if (image) hero.append(this.picture(image));
    else hero.append(this.element("info-pattern"), this.icon);
    if (this.tab === 2 && this.gallery.length) hero.addEventListener("click", () => this.cycle(1));
    const card = this.element("info-card");
    const header = this.element("info-head");
    const play = this.element("info-play", "", () => this.play());
    play.append(Glyph.hint("A"), Glyph.icon("play"));
    header.append(this.back(), this.element("page-title", tile.title), play);
    card.append(header);
    if (this.tab) {
      const content = this.element("info-copy");
      const summary = tile.description || (tile.folder ? tile.folder.slice(0, 12).map(item => item.title).join("  ·  ") : tile.title);
      const activity = tile.plays + " plays   ·   " + Math.floor(tile.seconds / 3600) + " h " + Math.floor(tile.seconds / 60) % 60 + " min";
      const gallery = this.gallery.length ? (this.image + 1) + " / " + this.gallery.length : "No artwork available";
      content.append(this.element("info-sub", this.tab === 1 ? tile.subtitle.toUpperCase() : tabs[this.tab]),
        this.element("info-text", ["", summary, gallery, this.achievements, activity][this.tab]));
      card.append(content);
    }
    const strip = this.element("info-tabs");
    tabs.forEach((name, i) => {
      const button = this.element("info-tab", "", () => this.select(i));
      button.append(Glyph.icon(icons[i], this.context.theme));
      if (this.tab === i && name) {
        button.setAttribute("data-active", "");
        button.append(this.element("tab-name", name));
      }
      strip.append(button);
    });
    this.node.replaceChildren(hero, card, strip);
  }
}

export class Notifications extends Panel {
  private items: Job[] = [];
  private cursor = 0;
  private message = "Loading notifications…";
  private jobs = new Map<string, Job>();
  private changed = (event: Event) => {
    const job = (event as CustomEvent<Job>).detail;
    this.jobs.set(job.id, job);
    this.update();
  };

  private update() {
    const selected = this.items[this.cursor]?.id;
    const children = new Map<string, Job>();
    const rows: Job[] = [];
    for (const job of this.jobs.values()) {
      const active = ["running", "queued", "paused"].includes(job.state);
      if (job.parent && (this.jobs.has(job.parent) || !active && job.state === "completed")) {
        if (active) children.set(job.parent, job);
        continue;
      }
      const transient = job.kind === "extract" || job.kind === "plugin"
        || job.kind === "download" && (job.params as { transient?: boolean } | null)?.transient;
      if (transient && !active && job.state !== "failed") continue;
      rows.push(job);
    }
    this.items = rows.sort((a, b) => b.createdAt - a.createdAt).map(job => {
      const child = children.get(job.id);
      return child ? { ...job, message: child.message ?? child.title, completed: child.completed, total: child.total } : job;
    });
    const index = this.items.findIndex(job => job.id === selected);
    if (index >= 0) this.cursor = index;
    this.render();
  }

  constructor(context: PanelHost, private clock: HTMLElement) {
    super(context, "notifications");
    this.node.addEventListener("click", event => { if (event.target === this.node) this.close(); });
    this.node.addEventListener("wheel", event => this.move(Math.sign((event as WheelEvent).deltaY)));
    this.clock.addEventListener("click", () => this.close());
    window.Polymer.jobs.addEventListener("jobchange", this.changed);
    this.render();
    void window.Polymer.jobs.list().then(jobs => {
      if (!this.node.isConnected) return;
      for (const job of jobs) if (!this.jobs.has(job.id)) this.jobs.set(job.id, job);
      this.message = "No notifications";
      this.update();
    }).catch(error => { this.message = String(error); this.render(); });
  }

  override close() {
    window.Polymer.jobs.removeEventListener("jobchange", this.changed);
    super.close();
  }

  protected handle(action: InputAction) {
    if (["back", "next", "pause"].includes(action.type)) this.close();
    else if (action.type === "activate") this.dismiss(this.items[this.cursor]);
    else if (action.type === "move") this.move(action.direction === "up" ? -1 : 1);
    return true;
  }

  private move(delta: number) {
    this.cursor += delta;
    this.render();
  }

  private dismiss(job?: Job) {
    if (!job || !["completed", "cancelled", "partial", "failed"].includes(job.state)) return;
    void window.Polymer.jobs.dismiss(job.id).then(() => { this.jobs.delete(job.id); this.update(); }).catch(error => {
      this.message = String(error);
      this.render();
    });
  }

  private render() {
    const panel = this.element("notice-panel");
    panel.append(this.clock, this.element("notice-title", "Notifications"));
    const count = Math.max(1, Math.floor((this.screen.height / parseFloat(this.node.style.fontSize) - 108) / 68));
    this.cursor = Math.max(0, Math.min(this.cursor, this.items.length - 1));
    const first = Math.max(0, this.cursor - count + 1);
    if (!this.items.length) {
      const empty = this.element("notice-empty");
      empty.append(Glyph.icon("grub", this.context.theme), this.element("notice-title", this.message));
      panel.append(empty);
    }
    for (const [i, job] of this.items.slice(first, first + count).entries()) {
      const row = this.element("job", "", () => this.dismiss(job));
      row.toggleAttribute("data-active", this.cursor === first + i);
      const status = this.element("secondary");
      const message = (job.error ?? job.message ?? job.state).split("\n")[0].replace(/^(Error: )+/, "");
      if (["queued", "paused", "running"].includes(job.state) && (job.total || ["download", "plugin", "extract"].includes(job.kind))) {
        status.className = "";
        Meter.draw(status, { message, completed: job.completed, total: job.total });
      } else status.textContent = message;
      row.append(this.element("primary", job.title), status);
      panel.append(row);
    }
    this.node.replaceChildren(panel);
  }
}
