import { createSignal, For, Show } from "solid-js";
import { render } from "@solidjs/web";
import type { AchievementUnlock, Job } from "@polymer-fe/frontend";
import { NotificationCenter, type Notification } from "@polymer-fe/frontend/notifications";
import type { Cocoon } from "./theme";

export type Progress = { message: string; completed?: number | null; total?: number | null };

export function Meter(props: { status: Progress; class?: string; id?: string }) {
  const percent = () => {
    const total = props.status.total ?? 0;
    return total > 0 ? Math.max(0, Math.min(100, (props.status.completed ?? 0) * 100 / total)) : undefined;
  };
  return <div class={"meter " + (props.class ?? "")} data-package={props.id}
    data-wait={percent() === undefined ? "" : undefined} style={{ "--done": (percent() ?? 30) + "%" }}>
    <div class="secondary">{props.status.message}{percent() === undefined ? "" : "  " + Math.floor(percent()!) + "%"}</div>
    <div class="meter-track"><div /></div>
  </div>;
}

export function JobCard(props: { title: string; message: string; progress?: Progress; active?: boolean; state?: string; dismiss(): void }) {
  return <div class="job" role="status" data-active={props.active ? "" : undefined} data-state={props.state} onClick={props.dismiss}>
    <div class="primary">{props.title}</div>
    <Show when={props.progress} fallback={<div class="secondary">{props.message.split("\n")[0].replace(/^(Error: )+/, "")}</div>}>
      {status => <Meter status={status()} />}
    </Show>
  </div>;
}

export class Activity {
  private counter = createSignal("");
  readonly count = this.counter[0];
  private center = new NotificationCenter(window.Polymer, items => this.render(items));
  private stack = document.createElement("div");
  private visible = new Map<string, string>();
  private notices = createSignal<Notification[]>([]);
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
    this.counter[1](text);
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
    const [notices] = this.notices;
    const dispose = render(() => <For each={notices()} keyed={false}>{item =>
      <JobCard title={item().title} message={item().message} state={item().state}
        progress={item().state === "running" && item().total ? item() : undefined}
        dismiss={() => this.center.dismiss(item().id)} />
    }</For>, this.stack);
    this.stack.className = "silk-menu notices";
    host.append(this.stack);
    window.Polymer.jobs.addEventListener("jobchange", this.jobsChanged);
    this.center.start();
    window.addEventListener("pagehide", () => {
      window.Polymer.jobs.removeEventListener("jobchange", this.jobsChanged);
      this.center.dispose();
      dispose();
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
    if (shown.some(item => item.state !== "running" && this.visible.get(item.id) !== item.state)) this.sound();
    this.visible = new Map(shown.map(item => [item.id, item.state]));
    this.notices[1](shown.map(item => ({ ...item })));
  }
}
