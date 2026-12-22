import type { FirmwareDescription, ImportedKey, Job } from "@polymer-fe/frontend";
import type { MenuEntry, MenuPage } from "./menu";

export type FirmwareHost = Readonly<{
  refresh(): void;
  failed(title: string, error: unknown): void;
}>;

type PlatformFiles = Readonly<{ platform: string; firmware: readonly FirmwareDescription[]; keys: readonly ImportedKey[] }>;

/** Imports BIOS, firmware and key files, and lists what each platform has installed. */
export class FirmwareMenu {
  private library = window.Polymer.library;
  private list: readonly PlatformFiles[] = [];
  private importing = new Set<string>();

  constructor(private host: FirmwareHost) {
    void this.load();
  }

  private jobChanged = (event: Event) => {
    const job = (event as CustomEvent<Job>).detail;
    if (!this.importing.has(job.id) || ["queued", "running", "paused"].includes(job.state)) return;
    this.importing.delete(job.id);
    if (job.state === "failed") this.host.failed("Import failed", new Error(job.error ?? job.title));
    void this.load();
  };

  private async load() {
    try {
      const [firmware, keys] = await Promise.all([this.library.firmware.platforms(), this.library.keys.platforms()]);
      this.list = await Promise.all([...new Set([...firmware, ...keys])].sort().map(async platform => ({
        platform,
        firmware: firmware.includes(platform) ? await this.library.firmware.list(platform) : [],
        keys: keys.includes(platform) ? await this.library.keys.list(platform) : [],
      })));
    } catch (error) {
      this.host.failed("Firmware and keys", error);
    }
    this.host.refresh();
  }

  private async import() {
    let handles: FileSystemFileHandle[];
    try {
      handles = await showOpenFilePicker({ multiple: true });
    } catch {
      return;
    }
    for (const handle of handles) {
      await this.library.import({ path: handle }).then(job => {
        if (job.state === "queued" || job.state === "running") this.importing.add(job.id);
        else void this.load();
      }, error => this.host.failed("Import failed", error));
    }
    this.host.refresh();
  }

  private name(platform: string) {
    return window.Polymer.machine(platform)?.name ?? platform;
  }

  private platformPage(platform: string): MenuPage {
    const menu = this;
    const files = () => menu.list.find(entry => entry.platform === platform);
    return {
      get title() { return menu.name(platform); },
      get text() {
        const firmware = files()?.firmware ?? [];
        return firmware.length ? `Firmware: ${firmware.map(file => file.names[0] ?? file.label).join(", ")}` : "No firmware installed.";
      },
      get entries(): MenuEntry[] {
        return (files()?.keys ?? []).map((key): MenuEntry => ({ kind: "submenu", label: key.id, open: () => menu.keyPage(platform, key) }));
      },
    };
  }

  private keyPage(platform: string, key: ImportedKey): MenuPage {
    const menu = this;
    let removed = false;
    return {
      title: key.id,
      get text() {
        return removed ? "Removed." : [key.namespace === "content" ? "Content key" : "System key", key.titleId].filter(Boolean).join(" · ");
      },
      get entries(): MenuEntry[] {
        return removed ? [] : [{ kind: "action", label: "Remove", run: () => void menu.library.keys.remove(platform, key.namespace, key.id).then(() => {
          removed = true;
          return menu.load();
        }, error => menu.host.failed("Remove key", error)) }];
      },
    };
  }

  page(): MenuPage {
    const menu = this;
    window.Polymer.jobs.addEventListener("jobchange", this.jobChanged);
    return {
      title: "Firmware and keys",
      closed: () => window.Polymer.jobs.removeEventListener("jobchange", menu.jobChanged),
      get text() { return menu.importing.size ? "Importing…" : "BIOS, firmware and key files are recognized and kept for the emulators that need them."; },
      get entries(): MenuEntry[] {
        return [
          { kind: "action", label: "Import files", run: () => void menu.import() },
          ...menu.list.map((entry): MenuEntry => ({
            kind: "submenu",
            label: `${menu.name(entry.platform)} (${[entry.firmware.length && `${entry.firmware.length} firmware`, entry.keys.length && `${entry.keys.length} ${entry.keys.length === 1 ? "key" : "keys"}`].filter(Boolean).join(", ")})`,
            open: () => menu.platformPage(entry.platform),
          })),
        ];
      },
    };
  }
}
