import type { Job, JobKind, JobsApi, JobState } from "./polymer";

export const JOB_KIND_LABELS: Readonly<Record<JobKind, string>> = {
  scrape: "Scraping",
  install: "Installing",
  bootstrap: "System setup",
  plugin: "Plugin",
  import: "Importing",
  check: "Checking updates",
  update: "Updating",
  download: "Downloading",
  refresh: "Refreshing",
  scan: "Scanning",
  extract: "Extracting",
};

export const JOB_STATE_LABELS: Readonly<Record<JobState, string>> = {
  queued: "Queued",
  running: "Running",
  paused: "Paused",
  completed: "Completed",
  partial: "Partial",
  failed: "Failed",
  cancelled: "Cancelled",
};

export class JobRegistry extends EventTarget {
  private static instances = new WeakMap<JobsApi, JobRegistry>();
  private items = new Map<string, Job>();
  private refs = 0;

  constructor(private readonly api: JobsApi = window.Polymer.jobs) {
    super();
  }

  static shared(api: JobsApi = window.Polymer.jobs): JobRegistry {
    let instance = JobRegistry.instances.get(api);
    if (!instance) {
      instance = new JobRegistry(api);
      JobRegistry.instances.set(api, instance);
    }
    return instance;
  }

  static active(job: Job): boolean {
    return job.state === "running";
  }

  static pending(job: Job): boolean {
    return job.state === "queued" || job.state === "paused";
  }

  static installing(job: Job): boolean {
    return job.kind === "install" && (job.state === "queued" || job.state === "running");
  }

  static percent(job: Job): number | null {
    return job.total ? Math.min(100, Math.floor(100 * (job.completed ?? 0) / job.total)) : null;
  }

  get list(): Job[] {
    return [...this.items.values()].sort((a, b) => b.createdAt - a.createdAt);
  }

  retain(): () => void {
    if (this.refs++ === 0) {
      this.api.addEventListener("jobchange", this.onJobChange);
      void this.refresh();
    }
    let released = false;
    return () => {
      if (released) return;
      released = true;
      if (--this.refs === 0) this.api.removeEventListener("jobchange", this.onJobChange);
    };
  }

  async refresh(): Promise<void> {
    try {
      const listed = await this.api.list();
      for (const job of listed) {
        const known = this.items.get(job.id);
        if (!known || job.updatedAt >= known.updatedAt) this.items.set(job.id, job);
      }
      this.changed();
    } catch {
      return;
    }
  }

  async cancel(id: string): Promise<Job> {
    return this.api.cancel(id);
  }

  async retry(id: string): Promise<Job> {
    return this.api.retry(id);
  }

  async dismiss(id: string): Promise<void> {
    await this.api.dismiss(id);
    if (this.items.delete(id)) this.changed();
  }

  private readonly onJobChange = (event: Event) => {
    const job = (event as CustomEvent<Job>).detail;
    this.items.set(job.id, job);
    this.changed();
  };

  private changed() {
    this.dispatchEvent(new Event("change"));
  }
}
