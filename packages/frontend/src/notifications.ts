import type { AchievementUnlock, Job, JobsApi, LaunchInstance, MachineSpec, PluginApi } from "./polymer";
import { PluginIconCache } from "./plugins";

export type NotificationState = "running" | "complete" | "error" | "info";
export type Notification = { id: string; title: string; message: string; state: NotificationState; icon?: string; completed?: number; total?: number; dismissed: boolean; transient?: boolean; kind?: Job["kind"]; pluginId?: string; parent?: string | null };

const ISSUE_TITLES = {
  quickresumeerror: "Suspend failed",
  pauseresumeerror: "Resume failed",
  controllerchangeerror: "Controller update failed",
} as const;

export class NotificationCenter {
  private items = new Map<string, Notification>();
  private timers = new Map<string, ReturnType<typeof setTimeout>>();
  private icons = new Map<string, string | undefined>();

  constructor(
    private polymer: Readonly<{ jobs: JobsApi; plugin: PluginApi; machine(id: string): MachineSpec | null }>,
    private changed: (items: Notification[]) => void,
  ) {}

  start() {
    this.polymer.jobs.addEventListener("jobchange", this.jobChanged);
    void this.polymer.jobs.list().then(jobs => jobs.filter(job => job.state === "queued" || job.state === "running").forEach(this.receive));
  }

  dispose() {
    this.polymer.jobs.removeEventListener("jobchange", this.jobChanged);
    for (const timer of this.timers.values()) clearTimeout(timer);
    this.timers.clear();
  }

  watchLaunch(instance: LaunchInstance): () => void {
    const achievement = (event: Event) => {
      const unlock = (event as CustomEvent<AchievementUnlock>).detail;
      const suffix = unlock.hardcore ? " · Hardcore" : "";
      this.upsert({
        id: `achievement:${unlock.achievement.id}`,
        title: unlock.achievement.title,
        message: `${unlock.achievement.description} (${unlock.achievement.points} pts${suffix})`,
        icon: unlock.achievement.badgeUrl,
        state: "info",
      });
    };
    const issueListeners = (Object.entries(ISSUE_TITLES) as [keyof typeof ISSUE_TITLES, string][]).map(([name, title]) => {
      const listener = (event: Event) => {
        const detail = (event as CustomEvent<{ message?: string; pause?: boolean }>).detail;
        if (name === "pauseresumeerror" && detail?.pause !== false) return;
        const message = detail?.message || title;
        this.upsert({ id: `launch:${name}`, title, message, state: "error" });
      };
      instance.addEventListener(name, listener);
      return [name, listener] as const;
    });
    instance.addEventListener("achievement", achievement);
    return () => {
      instance.removeEventListener("achievement", achievement);
      for (const [name, listener] of issueListeners) instance.removeEventListener(name, listener);
    };
  }

  upsert(next: Omit<Notification, "dismissed">) {
    const previous = this.items.get(next.id);
    const sameNotice = previous?.state === next.state
      && (next.state === "running" || previous.message === next.message);
    this.items.set(next.id, { ...next, dismissed: sameNotice ? previous!.dismissed : false });
    if (!sameNotice) this.schedule(next.id);
    this.publish();
  }

  remove(id: string) {
    clearTimeout(this.timers.get(id));
    this.timers.delete(id);
    if (this.items.delete(id)) this.publish();
  }

  dismiss(id: string) {
    const item = this.items.get(id);
    if (!item) return;
    if (item.state !== "running") return this.remove(id);
    clearTimeout(this.timers.get(id));
    this.timers.delete(id);
    this.items.set(id, { ...item, dismissed: true });
    this.publish();
  }

  reopen(id: string) {
    const item = this.items.get(id);
    if (!item) return;
    this.items.set(id, { ...item, dismissed: false });
    this.schedule(id);
    this.publish();
  }

  private publish() { this.changed([...this.items.values()]); }

  private schedule(id: string) {
    clearTimeout(this.timers.get(id));
    const item = this.items.get(id);
    if (!item || item.dismissed) return;
    const duration = item.state === "error" ? 8000 : item.state === "running" ? 5000 : 3500;
    this.timers.set(id, setTimeout(() => this.dismiss(id), duration));
  }

  private pluginIcon(id: string) {
    if (this.icons.has(id)) return this.icons.get(id);
    this.icons.set(id, undefined);
    void PluginIconCache.load(id, this.polymer.plugin).then(icon => {
      if (!icon) return;
      this.icons.set(id, icon);
      for (const [key, item] of this.items) {
        if (item.pluginId === id && !item.icon) this.items.set(key, { ...item, icon });
      }
      this.publish();
    });
    return undefined;
  }

  private readonly jobChanged = (event: Event) => this.receive((event as CustomEvent<Job>).detail);

  private readonly receive = (job: Job) => {
    if (job.kind === "scrape" || job.kind === "import" || job.kind === "check") return;
    if (job.kind === "refresh" && job.state !== "failed") return;
    const id = `job:${job.id}`;
    const transient = job.kind === "extract" || job.kind === "download" && (job.params as { transient?: boolean } | null)?.transient === true;
    if ((job.kind === "plugin" || transient) && job.state === "completed") return this.remove(id);
    const active = job.state === "queued" || job.state === "running" || job.state === "paused";
    const plugin = job.subject.pluginId;
    this.upsert({
      id, kind: job.kind, transient, parent: job.parent, title: plugin ? this.polymer.machine(plugin)?.name ?? job.title : job.title, pluginId: plugin,
      icon: job.icon ?? (plugin ? this.pluginIcon(plugin) : undefined),
      message: job.kind === "download" && job.state === "completed" ? `Downloaded ${job.title}` : job.error ?? job.message ?? "Waiting",
      state: active ? "running" : job.state === "completed" ? "complete" : "error",
      completed: active ? job.completed ?? undefined : undefined, total: active ? job.total ?? undefined : undefined,
    });
  };
}
