import type { AchievementUnlock, Job } from "@polymer-fe/frontend";
import { NotificationCenter, type Notification } from "@polymer-fe/frontend/notifications";
import type { Cocoon } from "./theme";

export type Progress = { message: string; completed?: number | null; total?: number | null };

export class Meter {
  static draw(node: HTMLElement, status: Progress) {
    const total = status.total ?? 0;
    const done = status.completed ?? 0;
    const percent = total > 0 ? Math.max(0, Math.min(100, done * 100 / total)) : undefined;
    const amount = percent === undefined ? "" : "  " + Math.floor(percent) + "%";
    node.classList.add("meter");
    if (!node.firstElementChild) {
      const label = document.createElement("div");
      label.className = "secondary";
      const track = document.createElement("div");
      track.className = "meter-track";
      track.append(document.createElement("div"));
      node.append(label, track);
    }
    node.firstElementChild!.textContent = status.message + amount;
    node.toggleAttribute("data-wait", percent === undefined);
    node.style.setProperty("--done", (percent ?? 30) + "%");
  }
}

export class Activity {
  readonly indicator = document.createElement("div");
  private center = new NotificationCenter(window.Polymer, items => this.render(items));
  private stack = document.createElement("div");
  private visible = new Map<string, HTMLElement>();
  private launchJob?: string;
  private unread = new Set<string>();
  private active = new Set<string>();

  read() {
    this.unread.clear();
    this.badge();
  }

  private badge() {
    const count = this.unread.size + this.active.size;
    const text = count > 99 ? "99+" : count ? String(count) : "";
    if (this.indicator.textContent !== text) this.indicator.textContent = text;
  }

  set launching(job: Job | undefined) {
    const id = job && "job:" + job.id;
    if (this.launchJob === id) return;
    this.launchJob = id;
    if (id) this.center.dismiss(id);
  }
  private jobsChanged = (event: Event) => {
    const job = (event as CustomEvent<Job>).detail;
    if (job.parent || job.kind === "extract") return;
    const download = job.kind === "download" || job.kind === "update" || job.kind === "refresh" && job.state === "failed"
      || job.kind === "plugin" && job.title.startsWith("Installing ");
    if (!download) return;
    if (["running", "queued", "paused"].includes(job.state)) this.active.add(job.id);
    else {
      this.active.delete(job.id);
      if (job.state === "failed" || job.state === "completed" && !(job.params as { transient?: boolean } | null)?.transient) this.unread.add(job.id);
    }
    this.badge();
  };

  constructor(host: HTMLElement, private sound: () => void) {
    this.indicator.className = "clock-count";
    this.indicator.setAttribute("role", "status");
    this.stack.className = "silk-menu notices";
    host.append(this.stack);
    window.Polymer.jobs.addEventListener("jobchange", this.jobsChanged);
    this.center.start();
    window.addEventListener("pagehide", () => {
      window.Polymer.jobs.removeEventListener("jobchange", this.jobsChanged);
      this.center.dispose();
    }, { once: true });
  }

  theme(theme: Cocoon) {
    theme.apply(this.stack);
  }

  announce(id: string, title: string, message: string, failed = false) {
    this.center.upsert({ id, title, message, state: failed ? "error" : "complete" });
  }

  achievement(unlock: AchievementUnlock) {
    const suffix = unlock.hardcore ? " · Hardcore" : "";
    this.center.upsert({
      id: `achievement:${unlock.achievement.id}`,
      title: unlock.achievement.title,
      message: `${unlock.achievement.description} (${unlock.achievement.points} pts${suffix})`,
      icon: unlock.achievement.badgeUrl,
      state: "info",
    });
  }

  private render(items: Notification[]) {
    const shown = items.filter(item => {
      if (item.dismissed || item.id === this.launchJob || item.parent) return false;
      return !item.kind || !["download", "extract", "plugin", "update", "refresh"].includes(item.kind);
    }).slice(-3);
    const next = new Map<string, HTMLElement>();
    const nodes = shown.map(item => {
      const existing = this.visible.get(item.id);
      if (existing && item.state === "running" && existing.lastElementChild?.classList.contains("meter")) {
        Meter.draw(existing.lastElementChild as HTMLElement, item);
        next.set(item.id, existing);
        return existing;
      }
      const node = document.createElement("div");
      next.set(item.id, node);
      node.className = "job";
      node.setAttribute("role", "status");
      node.setAttribute("data-state", item.state);
      const title = document.createElement("div");
      title.className = "primary";
      title.textContent = item.title;
      const body = document.createElement("div");
      if (item.state === "running" && item.total) {
        Meter.draw(body, item);
      } else {
        body.className = "secondary";
        body.textContent = item.message.split("\n")[0].replace(/^(Error: )+/, "");
      }
      node.append(title, body);
      node.addEventListener("click", () => this.center.dismiss(item.id));
      return node;
    });
    if (shown.some(item => item.state !== "running" && this.visible.get(item.id)?.getAttribute("data-state") !== item.state)) this.sound();
    this.visible = next;
    if (nodes.length !== this.stack.children.length || nodes.some((node, i) => node !== this.stack.children[i])) this.stack.replaceChildren(...nodes);
  }
}
