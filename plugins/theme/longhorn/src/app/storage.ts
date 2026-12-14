import type { ConsoleStorageVolume, DepotType, Job, StorageArtifact, StorageInspection, StorageRemovalPlan } from "@polymer-fe/frontend";
import type { MenuEntry, MenuPage } from "../render/menu";

const DEPOTS: Record<DepotType, string> = { system: "System title", app: "Application", appcontent: "Downloadable content", appupdate: "Update" };

export type StorageHost = Readonly<{
  refresh(): void;
  failed(title: string, error: unknown): void;
}>;

export class StorageMenu {
  private volumes: ConsoleStorageVolume[] | null = null;
  private inspections = new Map<string, StorageInspection>();
  private bootstrappable: string[] = [];
  private installs: Job[] = [];
  private ready: Promise<void>;
  private busy = false;

  constructor(private host: StorageHost) {
    window.Polymer.jobs.addEventListener("jobchange", this.changed);
    this.ready = this.run("System storage", async () => {
      const [volumes, platforms, jobs] = await Promise.all([window.Polymer.consolestorage.Storage.list({ kind: "nand" }), window.Polymer.consolestorage.platforms(), window.Polymer.jobs.list()]);
      this.volumes = volumes;
      this.bootstrappable = platforms.map(item => item.platform);
      this.installs = jobs.filter(StorageMenu.installing);
    });
  }

  private static installing(job: Job) {
    return job.kind === "install" && (job.state === "queued" || job.state === "running");
  }

  private static size(bytes: number) {
    return bytes >= 1073741824 ? `${(bytes / 1073741824).toFixed(2)} GB` : `${(bytes / 1048576).toFixed(1)} MB`;
  }

  private static platformName(platform: string) {
    return window.Polymer.machine(platform)?.name ?? platform;
  }

  private changed = (event: Event) => {
    const job = (event as CustomEvent<Job>).detail;
    if (job.kind !== "install") return;
    this.installs = [...this.installs.filter(item => item.id !== job.id), ...StorageMenu.installing(job) ? [job] : []];
    if (StorageMenu.installing(job)) return this.host.refresh();
    void this.run("System storage", async () => {
      this.volumes = await window.Polymer.consolestorage.Storage.list({ kind: "nand" });
      await Promise.all(this.volumes.filter(volume => this.inspections.has(volume.id)).map(volume => this.inspect(volume)));
    });
  };

  private stop() {
    window.Polymer.jobs.removeEventListener("jobchange", this.changed);
  }

  private async run(title: string, work: () => Promise<unknown>) {
    try {
      await work();
    } catch (error) {
      this.host.failed(title, error);
    }
    this.host.refresh();
  }

  private async act(title: string, work: () => Promise<unknown>) {
    if (this.busy) return;
    this.busy = true;
    this.host.refresh();
    await this.run(title, async () => {
      try {
        await work();
      } finally {
        this.busy = false;
      }
    });
  }

  private async inspect(volume: ConsoleStorageVolume) {
    this.inspections.set(volume.id, await volume.inspect());
  }

  private recoverPage(volume: ConsoleStorageVolume): MenuPage {
    const menu = this;
    return {
      title: "Recover NAND?",
      get text() { return menu.busy ? "Working…" : menu.inspections.get(volume.id)?.dirty ? `Discard uncommitted changes to ${volume.label ?? StorageMenu.platformName(volume.platform)}? Installed content and save profiles are kept.` : "Recovered."; },
      get entries(): MenuEntry[] {
        return !menu.busy && menu.inspections.get(volume.id)?.dirty ? [{ kind: "action", label: "Discard and recover", run: () => void menu.act("Recover NAND", async () => menu.inspections.set(volume.id, await volume.recover())) }] : [];
      },
    };
  }

  private uninstallPage(volume: ConsoleStorageVolume, ids: string[]): MenuPage {
    const menu = this;
    let plan: StorageRemovalPlan | null = null, done = false;
    const name = (id: string) => menu.inspections.get(volume.id)?.artifacts.find(artifact => artifact.id === id)?.label ?? id;
    const prepare = (requested: string[]) => void menu.run("Uninstall", async () => { plan = await volume.artifacts.planRemoval(requested); });
    prepare(ids);
    return {
      title: "Uninstall",
      get text() {
        if (menu.busy) return "Working…";
        if (done) return "Uninstalled.";
        if (!plan) return "Loading…";
        return plan.affected.length ? `These titles depend on it and must be removed too: ${plan.affected.map(name).join(", ")}.` : `Remove ${plan.requested.map(name).join(", ")} from this NAND?`;
      },
      get entries(): MenuEntry[] {
        const removal = plan;
        if (menu.busy || done || !removal) return [];
        if (removal.affected.length) return [{ kind: "action", label: "Include dependent titles", run: () => prepare([...removal.requested, ...removal.affected]) }];
        return [{ kind: "action", label: "Uninstall", run: () => void menu.act("Uninstall", async () => { await volume.artifacts.uninstall(removal); done = true; await menu.inspect(volume); }) }];
      },
    };
  }

  private titlePage(volume: ConsoleStorageVolume, artifact: StorageArtifact): MenuPage {
    const menu = this;
    const inspection = () => menu.inspections.get(volume.id);
    return {
      title: artifact.label,
      text: [DEPOTS[artifact.depotType], artifact.version && `Version ${artifact.version}`, `${artifact.fileCount.toLocaleString()} files`, StorageMenu.size(artifact.byteLength),
        Date.parse(artifact.installed) > 0 && `Installed ${new Date(artifact.installed).toLocaleDateString()}`].filter(Boolean).join("\n"),
      get entries(): MenuEntry[] {
        const current = inspection();
        return current && !current.dirty && current.artifacts.some(item => item.id === artifact.id) ? [{ kind: "submenu", label: "Uninstall", open: () => menu.uninstallPage(volume, [artifact.id]) }] : [];
      },
    };
  }

  private platformPage(platform: string, closed?: () => void): MenuPage {
    const menu = this;
    const volume = () => menu.volumes?.find(item => item.platform === platform);
    void this.ready.then(() => {
      const found = volume();
      if (found) return this.run("System storage", () => this.inspect(found));
    });
    return {
      title: StorageMenu.platformName(platform),
      closed,
      get text() {
        const current = volume(), inspection = current && menu.inspections.get(current.id);
        const installs = menu.installs.filter(job => job.subject.platform === platform || (current && job.subject.storage === current.id))
          .map(job => `Installing ${job.title}${job.total ? ` · ${Math.round((job.completed ?? 0) / job.total * 100)}%` : ""}`);
        if (!current) return [!menu.volumes ? "Loading…" : "This system's storage appears when its first install finishes.", ...installs].join("\n");
        if (!inspection) return "Loading…";
        const total = inspection.artifacts.reduce((sum, artifact) => sum + artifact.byteLength, 0);
        return [menu.busy && "Working…", `${current.label ?? "Internal NAND"} · ${inspection.artifacts.length} titles · ${StorageMenu.size(total)}`,
          inspection.dirty && "This NAND has uncommitted changes. Recover it before launching or installing content.", ...installs].filter(Boolean).join("\n");
      },
      get entries(): MenuEntry[] {
        const current = volume(), inspection = current && menu.inspections.get(current.id);
        if (!current || !inspection) return [];
        const entries: MenuEntry[] = [];
        if (inspection.dirty) entries.push({ kind: "submenu", label: "Recover", open: () => menu.recoverPage(current) });
        else if (!menu.busy && menu.bootstrappable.includes(platform) && inspection.minimal === false) entries.push({ kind: "action", label: "Complete setup", run: () => void menu.act("Complete setup", async () => menu.inspections.set(current.id, await current.bootstrap())) });
        return [...entries, ...inspection.artifacts.map((artifact): MenuEntry => ({ kind: "submenu", label: artifact.label, open: () => menu.titlePage(current, artifact) }))];
      },
    };
  }

  page(platform?: string): MenuPage {
    const menu = this;
    if (platform) return this.platformPage(platform, () => this.stop());
    return {
      title: "System storage",
      closed: () => menu.stop(),
      get text() {
        if (!menu.volumes) return "Loading…";
        return menu.volumes.length || menu.installs.length ? undefined : "System storage is created when you install a title or set up a console.";
      },
      get entries(): MenuEntry[] {
        const platforms = new Set([...(menu.volumes ?? []).map(volume => volume.platform), ...menu.installs.flatMap(job => job.subject.platform ?? [])]);
        return [...platforms].map((item): MenuEntry => ({ kind: "submenu", label: StorageMenu.platformName(item), open: () => menu.platformPage(item) }));
      },
    };
  }
}
