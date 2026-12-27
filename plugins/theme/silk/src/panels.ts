import type { LaunchDownload } from "@polymer-fe/frontend/launch";
import { FocusMotion } from "./motion";
import { Meter } from "./activity";
import type { InputAction, NavigationRouter } from "@polymer-fe/frontend/navigation";
import type { Job } from "@polymer-fe/frontend";
import type { LibraryAchievements } from "@polymer-fe/frontend/achievements";
import { JobRegistry } from "@polymer-fe/frontend/jobs";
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
  private closing = false;
  private drop = 0;
  private fade = 0;
  private backdrop = this.element("info-background");
  private hero = this.element("info-hero");
  private footer = this.element("info-footer");
  private motion = 0;
  private expansion = 0;
  private weight = 0;
  private alpha = 0;

  constructor(context: PanelHost, private tile: Tile, private icon: HTMLElement, achievements: LibraryAchievements, private launch: () => void) {
    super(context, "info-view");
    this.hero.addEventListener("click", () => { if (this.tab === 2 && this.gallery.length) this.cycle(1); });
    this.node.append(this.backdrop, this.hero, this.footer);
    this.gallery = [...new Set([tile.hero, tile.art, tile.logo].filter((src): src is string => !!src))];
    this.render();
    this.slide(true);
    if (tile.selected) void achievements.load(tile.selected.path).then(set => {
      if (!set || !this.node.isConnected) return;
      this.achievements = set.completion.unlocked + " of " + set.completion.total + " unlocked";
      if (this.tab === 3) this.render();
    }).catch(() => {});
  }

  private slide(open: boolean) {
    cancelAnimationFrame(this.motion);
    const start = performance.now();
    const from = this.drop, fade = this.fade, target = open ? 1 : 0;
    const frame = (now: number) => {
      const elapsed = this.context.theme.settings.animation_speed === "NONE" ? 400 : now - start;
      const drop = from + (target - from) * FocusMotion.standard(elapsed / 300);
      if (drop !== this.drop || now === start) {
        this.drop = drop;
        this.hero.style.transform = "translateY(" + (drop - 1) * 100 + "%)";
        this.footer.style.transform = "translateY(" + (1 - drop) * 100 + "%)";
      }
      this.fade = fade + (target - fade) * FocusMotion.standard(elapsed / 400);
      this.backdrop.style.opacity = String(this.fade);
      if (elapsed < 400) this.motion = requestAnimationFrame(frame);
      else if (!open) super.close();
    };
    frame(start);
  }

  override close() {
    if (this.closing) return;
    this.closing = true;
    cancelAnimationFrame(this.expansion);
    this.slide(false);
  }

  private select(index: number) {
    if (this.closing) return;
    const previous = this.tab;
    this.tab = (index + tabs.length) % tabs.length;
    this.screen.feedback?.("navigate");
    this.render();
    if (!!previous === !!this.tab) return;
    cancelAnimationFrame(this.expansion);
    const start = performance.now();
    const weight = this.weight, alpha = this.alpha;
    const target = this.tab ? 1 : 0;
    const frame = (now: number) => {
      if (!this.node.isConnected) return;
      const elapsed = this.context.theme.settings.animation_speed === "NONE" ? 550 : now - start;
      this.weight = weight + (target - weight) * FocusMotion.standard(elapsed / (target ? 500 : 220));
      this.alpha = alpha + (target - alpha) * FocusMotion.standard((elapsed - (target ? 150 : 0)) / (target ? 400 : 130));
      this.footer.style.setProperty("--info-height", this.weight * 85 + "em");
      this.footer.style.setProperty("--info-alpha", String(this.alpha));
      if (elapsed < (target ? 550 : 220)) this.expansion = requestAnimationFrame(frame);
      else if (!target) this.node.querySelector(".info-copy")?.remove();
    };
    frame(start);
  }

  private play() {
    if (this.closing) return;
    cancelAnimationFrame(this.motion);
    cancelAnimationFrame(this.expansion);
    super.close();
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
    const leaving = !this.tab && this.weight ? this.node.querySelector(".info-copy") : null;
    const hero = this.hero;
    const image = this.tab === 2 ? this.gallery[this.image] : tile.hero;
    if (image) {
      if (hero.firstElementChild?.getAttribute("src") !== image) hero.replaceChildren(this.picture(image));
    } else if (!hero.contains(this.icon)) hero.replaceChildren(this.element("info-pattern"), this.icon);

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
    } else if (leaving) card.append(leaving);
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
    this.footer.replaceChildren(card, strip);
  }
}

export class Notifications extends Panel {
  private readonly registry = JobRegistry.shared();
  private panel = this.element("notice-panel");
  private header = this.element("notice-header");
  private clear = this.element("notice-clear", "", () => void this.dismiss(this.items));
  private clearing = false;
  private rows = new Map<string, HTMLElement>();
  private items: Job[] = [];
  private cursor = 0;
  private message = "Loading notifications…";
  private release: () => void;
  private changed = () => {
    this.message = "No notifications";
    if (!this.clearing) this.update();
  };

  private update() {
    const selected = this.items[this.cursor]?.id;
    const all = this.registry.list;
    const byId = new Map(all.map(job => [job.id, job]));
    const transfers: Job[] = [];
    const covered = new Set<string>();
    const children = new Map<string, Job>();
    for (const job of all) {
      if (!this.active(job)) continue;
      if (job.parent) children.set(job.parent, job);
      if (job.kind !== "download" && job.kind !== "extract") continue;
      let title = job.title;
      let task: Job | undefined = job;
      while (task && !covered.has(task.id)) {
        covered.add(task.id);
        if (task.kind === "plugin") title = task.title.replace(/^Installing /, "");
        task = task.parent ? byId.get(task.parent) : undefined;
      }
      const message = job.state === "running" ? (job.kind === "download" ? "Downloading" : "Extracting") : job.state;
      transfers.push({ ...job, title, message });
    }
    const rows = all.filter(job => {
      if (covered.has(job.id) || job.parent && (byId.has(job.parent) || job.state === "completed")) return false;
      const transient = job.kind === "extract" || job.kind === "plugin" && !job.title.startsWith("Installing ")
        || job.kind === "download" && (job.params as { transient?: boolean } | null)?.transient;
      return !transient || this.active(job) || job.state === "failed";
    });
    this.items = transfers.concat(rows.map(job => {
      if (job.kind === "plugin" && job.state === "completed") return { ...job, title: job.title.replace(/^Installing /, ""), message: "Installed" };
      const child = children.get(job.id);
      return child ? { ...job, message: child.message ?? child.title, completed: child.completed, total: child.total } : job;
    }));
    const index = this.items.findIndex(job => job.id === selected);
    if (index >= 0) this.cursor = index;
    this.render();
  }

  constructor(context: PanelHost, private clock: HTMLElement) {
    super(context, "notifications");
    this.node.addEventListener("click", event => { if (event.target === this.node) this.close(); });
    this.node.addEventListener("wheel", event => this.move(Math.sign((event as WheelEvent).deltaY)));
    this.clock.querySelector(".clock-count")?.remove();
    this.clock.addEventListener("click", () => this.close());
    this.clear.setAttribute("role", "button");
    this.clear.append(Glyph.hint("Y"), this.element("primary", "Clear all"));
    this.header.append(this.element("notice-title", "Notifications"));
    this.node.append(this.panel);
    this.registry.addEventListener("change", this.changed);
    this.release = this.registry.retain();
    this.update();
  }

  override close() {
    this.registry.removeEventListener("change", this.changed);
    this.release();
    super.close();
  }

  protected handle(action: InputAction) {
    if (["back", "next", "pause"].includes(action.type)) this.close();
    else if (action.type === "activate") void this.dismiss(this.items.slice(this.cursor, this.cursor + 1));
    else if (action.type === "option") void this.dismiss(this.items);
    else if (action.type === "move") this.move(action.direction === "up" ? -1 : 1);
    return true;
  }

  private move(delta: number) {
    const next = this.cursor + delta;
    if (next === this.cursor || !this.items[next]) return;
    this.cursor = next;
    this.screen.feedback?.("navigate");
    this.render();
  }

  private active(job: Job) {
    return JobRegistry.active(job) || JobRegistry.pending(job);
  }

  private async dismiss(items: Job[]) {
    if (this.clearing) return;
    const ids = new Set(items.filter(job => !this.active(job)).map(job => job.id));
    if (!ids.size) return;
    this.clearing = true;
    this.clear.remove();
    const all = this.registry.list;
    const byId = new Map(all.map(job => [job.id, job]));
    const jobs = all.filter(job => {
      if (this.active(job)) return false;
      let task: Job | undefined = job;
      while (task && !ids.has(task.id)) task = task.parent ? byId.get(task.parent) : undefined;
      return !!task;
    });
    for (const job of jobs) {
      try {
        await this.registry.dismiss(job.id);
      } catch (error) {
        console.warn("silk: dismiss notification", error);
      }
    }
    this.clearing = false;
    if (this.node.isConnected) this.update();
  }

  private render() {
    const canClear = !this.clearing && this.items.some(job => !this.active(job));
    if (canClear && !this.clear.parentElement) this.header.append(this.clear);
    else if (!canClear) this.clear.remove();
    const count = Math.max(1, Math.floor((this.screen.height / parseFloat(this.node.style.fontSize) - 126) / 70));
    this.cursor = Math.max(0, Math.min(this.cursor, this.items.length - 1));
    const first = Math.max(0, this.cursor - count + 1);
    const rows = new Map<string, HTMLElement>();
    for (const [i, job] of this.items.slice(first, first + count).entries()) {
      let row = this.rows.get(job.id);
      if (!row) {
        row = this.element("job", "", () => {
          const current = this.items.find(item => item.id === job.id);
          if (current) void this.dismiss([current]);
        });
        row.append(this.element("primary"), this.element("secondary"));
      }
      rows.set(job.id, row);
      row.toggleAttribute("data-active", this.cursor === first + i);
      if (row.firstElementChild!.textContent !== job.title) row.firstElementChild!.textContent = job.title;
      const status = row.lastElementChild as HTMLElement;
      const message = (job.error ?? job.message ?? job.state).split("\n")[0].replace(/^(Error: )+/, "");
      if (this.active(job) && (job.total || ["download", "plugin", "extract"].includes(job.kind))) {
        status.className = "meter";
        Meter.draw(status, { message, completed: job.completed, total: job.total });
      } else {
        status.className = "secondary";
        status.textContent = message;
      }
    }
    this.rows = rows;
    const nodes = [this.clock, this.header, ...rows.values()];
    if (!this.items.length) {
      const empty = this.element("notice-empty");
      empty.append(Glyph.icon("grub", this.context.theme), this.element("notice-title", this.message));
      nodes.push(empty);
    }
    if (nodes.length !== this.panel.children.length || nodes.some((node, i) => node !== this.panel.children[i])) this.panel.replaceChildren(...nodes);
  }
}
