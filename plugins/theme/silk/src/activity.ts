import type { Job } from "@polymer-fe/frontend";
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
  private center = new NotificationCenter(window.Polymer, items => this.render(items));
  private stack = document.createElement("div");
  private jobs = new Map<string, Job>();
  private visible = new Map<string, HTMLElement>();
  private launchJob?: string;

  set launching(job: Job | undefined) {
    const id = job && "job:" + job.id;
    if (this.launchJob === id) return;
    this.launchJob = id;
    if (id) this.center.dismiss(id);
  }
  private jobsChanged = (event: Event) => {
    const job = (event as CustomEvent<Job>).detail;
    this.jobs.set("job:" + job.id, job);
  };

  constructor(host: HTMLElement, private sound: () => void) {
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

  private render(items: Notification[]) {
    const live = new Set(items.map(item => item.id));
    for (const id of this.jobs.keys()) if (!live.has(id)) this.jobs.delete(id);
    const shown = items.filter(item => {
      const job = this.jobs.get(item.id);
      if (item.dismissed || item.id === this.launchJob || job?.kind === "plugin" && job.subject.pluginId === "silk") return false;
      return !job?.parent || item.state === "running" && (job.kind === "download" || job.kind === "extract");
    }).slice(-3);
    const next = new Map<string, HTMLElement>();
    const nodes = shown.map(item => {
      const existing = this.visible.get(item.id);
      if (existing && item.state === "running" && existing.lastElementChild?.classList.contains("meter")) {
        Meter.draw(existing.lastElementChild as HTMLElement, this.progress(item));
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
      const parent = this.jobs.get(item.id)?.parent;
      const task = parent && this.jobs.get("job:" + parent);
      title.textContent = task ? task.title.replace(/^Installing /, "") : item.title;
      const body = document.createElement("div");
      if (item.state === "running" && (item.total || item.kind === "download" || item.kind === "extract")) {
        Meter.draw(body, this.progress(item));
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

  private progress(item: Notification): Progress {
    return { ...item, message: item.kind === "download" ? "Downloading" : item.kind === "extract" ? "Extracting" : item.message };
  }
}
