import { createSignal, For, Show } from "solid-js";
import { render } from "@solidjs/web";
import type { AchievementUnlock, Job, StatusBarNotification } from "@polymer-fe/frontend";
import { NotificationCenter, type Notification } from "@polymer-fe/frontend/notifications";
import { Glyph } from "./glyph";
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

export function JobCard(props: { title: string; message: string; progress?: Progress; icon?: string | null; symbol?: string; clear?(): void; active?: boolean; state?: string; dismiss(): void }) {
  return <div class="job" role="status" data-active={props.active ? "" : undefined} data-state={props.state} onClick={props.dismiss}>
    <Show when={props.symbol}>
      <div class="job-icon"><Show when={props.icon} fallback={<Glyph name={props.symbol!} />}>{src => <img src={src()} />}</Show></div>
    </Show>
    <Show when={props.clear}>
      <div class="job-dismiss" role="button" aria-label="Dismiss" onClick={event => { event.stopPropagation(); props.clear?.(); }}>×</div>
    </Show>
    <div class="primary">{props.title}</div>
    <Show when={props.progress} fallback={<div class="secondary">{props.message.split("\n")[0].replace(/^(Error: )+/, "")}</div>}>
      {status => <Meter status={status()} />}
    </Show>
  </div>;
}

export class Activity {
  private counter = createSignal("");
  private device = createSignal<readonly StatusBarNotification[]>([]);
  readonly notifications = this.device[0];
  private revision = 0;
  private synced = false;
  private refreshDevice = async (event?: Event) => {
    const api = window.Polymer.android?.notifications;
    if (!api) return;
    if (this.synced && event instanceof CustomEvent && event.type.startsWith("notification")) {
      const item = event.detail as StatusBarNotification;
      const items = this.notifications().filter(entry => entry.key !== item.key);
      if (event.type === "notificationposted" && !item.notification.groupSummary) items.unshift(item);
      this.device[1](items);
      this.badge();
      return;
    }
    this.synced = false;
    const revision = ++this.revision;
    const items = api.connected ? await api.getActiveNotifications().catch(() => []) : [];
    if (revision !== this.revision) return;
    this.synced = api.connected;
    this.device[1](items.filter(item => !item.notification.groupSummary).sort((a, b) => b.postTime - a.postTime));
    this.badge();
  };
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
    const count = this.unread.size + this.active.size + this.notifications().length;
    const text = count ? String(Math.min(999, count)) : "";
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
    const api = window.Polymer.android?.notifications;
    const events = ["listenerconnected", "listenerdisconnected", "notificationposted", "notificationremoved"];
    for (const event of events) api?.addEventListener(event, this.refreshDevice);
    void this.refreshDevice();
    window.addEventListener("pagehide", () => {
      window.Polymer.jobs.removeEventListener("jobchange", this.jobsChanged);
      for (const event of events) api?.removeEventListener(event, this.refreshDevice);
      this.revision++;
      this.center.dispose();
      dispose();
    }, { once: true });
  }

  theme(theme: Cocoon) {
    theme.apply(this.stack);
    this.stack.toggleAttribute("data-bottom", theme.settings.dock_on_top === true);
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
