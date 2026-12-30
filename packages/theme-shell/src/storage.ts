import type { ConsoleStorageVolume, StorageArtifact, StorageRemovalPlan } from "@polymer-fe/frontend";
import { formatBytes } from "@polymer-fe/frontend/format";
import { platformName } from "@polymer-fe/frontend/platform";
import { DEPOTS, NandStorageController } from "@polymer-fe/frontend/storage";
import type { MenuEntry, MenuPage } from "./menu";

export type StorageHost = Readonly<{
  refresh(): void;
  failed(title: string, error: unknown): void;
}>;

export class StorageMenu {
  private readonly controller = new NandStorageController();
  private lastTitle = "System storage";

  constructor(private host: StorageHost) {
    this.controller.addEventListener("change", this.changed);
    this.controller.addEventListener("error", this.errored);
    void this.controller.start();
  }

  private readonly changed = () => this.host.refresh();
  private readonly errored = (event: Event) => this.host.failed(this.lastTitle, (event as CustomEvent<unknown>).detail);

  private stop() {
    this.controller.removeEventListener("change", this.changed);
    this.controller.removeEventListener("error", this.errored);
    this.controller.dispose();
  }

  private recoverPage(volume: ConsoleStorageVolume): MenuPage {
    const menu = this;
    return {
      title: "Recover NAND?",
      get text() { return menu.controller.busy ? "Working…" : menu.controller.inspection(volume.id)?.dirty ? `Discard uncommitted changes to ${volume.label ?? platformName(volume.platform)}? Installed content and save profiles are kept.` : "Recovered."; },
      get entries(): MenuEntry[] {
        return !menu.controller.busy && menu.controller.inspection(volume.id)?.dirty ? [{ kind: "action", label: "Discard and recover", run: () => { menu.lastTitle = "Recover NAND"; void menu.controller.recover(volume); } }] : [];
      },
    };
  }

  private uninstallPage(volume: ConsoleStorageVolume, ids: string[]): MenuPage {
    const menu = this;
    let plan: StorageRemovalPlan | null = null, done = false;
    const name = (id: string) => menu.controller.inspection(volume.id)?.artifacts.find(artifact => artifact.id === id)?.label ?? id;
    const prepare = (requested: string[]) => {
      menu.lastTitle = "Uninstall";
      void menu.controller.planRemoval(volume, requested).then(result => {
        if (result) plan = result;
        menu.host.refresh();
      });
    };
    prepare(ids);
    return {
      title: "Uninstall",
      get text() {
        if (menu.controller.busy) return "Working…";
        if (done) return "Uninstalled.";
        if (!plan) return "Loading…";
        return plan.affected.length ? `These titles depend on it and must be removed too: ${plan.affected.map(name).join(", ")}.` : `Remove ${plan.requested.map(name).join(", ")} from this NAND?`;
      },
      get entries(): MenuEntry[] {
        const removal = plan;
        if (menu.controller.busy || done || !removal) return [];
        if (removal.affected.length) return [{ kind: "action", label: "Include dependent titles", run: () => prepare([...removal.requested, ...removal.affected]) }];
        return [{ kind: "action", label: "Uninstall", run: () => {
          menu.lastTitle = "Uninstall";
          void menu.controller.uninstall(volume, removal).then(ok => {
            if (ok) done = true;
            menu.host.refresh();
          });
        } }];
      },
    };
  }

  private titlePage(volume: ConsoleStorageVolume, artifact: StorageArtifact): MenuPage {
    const menu = this;
    return {
      title: artifact.label, icon: artifact.icons[0], detail: true,
      text: [DEPOTS[artifact.depotType], artifact.version, formatBytes(artifact.byteLength),
        Date.parse(artifact.installed) > 0 && new Date(artifact.installed).toLocaleDateString()].filter(Boolean).join("\n"),
      get entries(): MenuEntry[] {
        const current = menu.controller.inspection(volume.id);
        return current && !current.dirty && current.artifacts.some(item => item.id === artifact.id) ? [{ kind: "submenu", label: "Uninstall", open: () => menu.uninstallPage(volume, [artifact.id]) }] : [];
      },
    };
  }

  private platformPage(platform: string, closed?: () => void): MenuPage {
    const menu = this;
    void this.controller.ready.then(() => {
      const found = this.controller.volume(platform);
      if (found) {
        this.lastTitle = "System storage";
        return this.controller.inspect(found);
      }
    });
    return {
      title: platformName(platform), detail: true,
      closed,
      get text() {
        const current = menu.controller.volume(platform), inspection = current && menu.controller.inspection(current.id);
        const installs = menu.controller.installsFor(platform, current?.id)
          .map(job => `Installing ${job.title}${job.total ? ` · ${Math.round((job.completed ?? 0) / job.total * 100)}%` : ""}`);
        if (!current) return [!menu.controller.volumes ? "Loading…" : "This system's storage appears when its first install finishes.", ...installs].join("\n");
        if (!inspection) return "Loading…";
        const total = inspection.artifacts.reduce((sum, artifact) => sum + artifact.byteLength, 0);
        return [menu.controller.busy && "Working…", `${current.label ?? "Internal NAND"} · ${inspection.artifacts.length} titles · ${formatBytes(total)}`,
          inspection.dirty && "This NAND has uncommitted changes. Recover it before launching or installing content.", ...installs].filter(Boolean).join("\n");
      },
      get entries(): MenuEntry[] {
        const current = menu.controller.volume(platform), inspection = current && menu.controller.inspection(current.id);
        if (!current || !inspection) return [];
        const entries: MenuEntry[] = [];
        if (inspection.dirty) entries.push({ kind: "submenu", label: "Recover", open: () => menu.recoverPage(current) });
        else if (!menu.controller.busy && menu.controller.canBootstrap(platform) && inspection.minimal === false) {
          entries.push({ kind: "action", label: "Complete setup", run: () => { menu.lastTitle = "Complete setup"; void menu.controller.bootstrap(current); } });
        }
        return [...entries, ...inspection.artifacts.map((artifact): MenuEntry => ({
          kind: "submenu", label: artifact.label, icon: artifact.icons[0] ?? null, open: () => menu.titlePage(current, artifact),
        }))];
      },
    };
  }

  page(platform?: string): MenuPage {
    const menu = this;
    if (platform) return this.platformPage(platform, () => this.stop());
    return {
      title: "System storage", detail: true,
      closed: () => menu.stop(),
      get text() {
        if (!menu.controller.volumes) return "Loading…";
        return menu.controller.volumes.length || menu.controller.installs.length ? undefined : "System storage is created when you install a title or set up a console.";
      },
      get entries(): MenuEntry[] {
        return menu.controller.platforms().map((item): MenuEntry => ({ kind: "submenu", label: platformName(item), platform: item, open: () => menu.platformPage(item) }));
      },
    };
  }
}
