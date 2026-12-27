export type JobKind = "scrape" | "install" | "bootstrap" | "plugin" | "import" | "check" | "update" | "download" | "refresh" | "scan" | "extract";
export type JobState = "queued" | "running" | "paused" | "completed" | "partial" | "failed" | "cancelled";
export type JobStep = Readonly<{ key: string; state: JobState; error: string | null }>;
/** Background work from any source. Persistent jobs survive restarts and resume. */
export type Job = Readonly<{
  id: string;
  kind: JobKind;
  state: JobState;
  parent: string | null;
  title: string;
  icon: string | null;
  subject: Readonly<{ platform?: string; storage?: string; binaryId?: string; pluginId?: string }>;
  params: unknown;
  message: string | null;
  completed: number | null;
  total: number | null;
  /** Kind-specific: a StorageInstallStatus while installing, the StorageArtifact once installed. */
  detail: unknown;
  error: string | null;
  persistent: boolean;
  createdAt: number;
  updatedAt: number;
  /** For scrapes, one step per scraper keyed by plugin id. */
  steps: readonly JobStep[];
}>;

export interface JobsApi extends EventTarget {
  /** Every known job, newest first; `jobchange` fires with each updated job. */
  list(): Promise<Job[]>;
  get(id: string): Promise<Job | null>;
  wait(id: string): Promise<Job>;
  /** Cancels a queued or paused job. */
  cancel(id: string): Promise<Job>;
  /** Starts a new job with a finished job's parameters. */
  retry(id: string): Promise<Job>;
  /** Removes a finished job. */
  dismiss(id: string): Promise<void>;
}
