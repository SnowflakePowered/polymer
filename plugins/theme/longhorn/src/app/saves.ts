import type { ConsoleStorageVolume, SaveCommitOperation, StorageSave, StorageSaveCommit } from "@polymer-fe/frontend";
import type { MenuEntry, MenuPage } from "../render/menu";

const OPERATIONS: Record<SaveCommitOperation, string> = { initialImport: "Imported", autosave: "Autosave", manual: "Manual", restore: "Restored" };

export type SaveHost = Readonly<{
  refresh(): void;
  failed(title: string, error: unknown): void;
}>;

export class SaveMenu {
  private volumes: ConsoleStorageVolume[] | null = null;
  private saves = new Map<string, StorageSave[]>();
  private history = new Map<string, StorageSaveCommit[]>();

  constructor(private host: SaveHost) {
    void this.run("Saves", async () => { this.volumes = (await window.Polymer.consolestorage.Storage.list()).filter(volume => volume.kind !== "nand"); });
  }

  private static when(timestamp: string) {
    return new Date(timestamp).toLocaleString(undefined, { year: "numeric", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
  }

  private static profile(volume: ConsoleStorageVolume) {
    return volume.label || (volume.kind === "battery" ? "Battery saves" : "Default");
  }

  private async run(title: string, work: () => Promise<unknown>) {
    try {
      await work();
    } catch (error) {
      this.host.failed(title, error);
    }
    this.host.refresh();
  }

  private load(volume: ConsoleStorageVolume) {
    this.saves.delete(volume.id);
    void this.run("Saves", async () => { this.saves.set(volume.id, (await volume.saves.list()).map(save => ({ ...save, title: save.title.normalize("NFKC").trim() }))); });
  }

  private loadHistory(volume: ConsoleStorageVolume, save: StorageSave) {
    const key = `${volume.id}:${save.id}`;
    this.history.delete(key);
    void this.run("Checkpoints", async () => { this.history.set(key, (await volume.saves.history(save.id)).sort((a, b) => Date.parse(b.timestamp) - Date.parse(a.timestamp))); });
  }

  private checkpointPage(volume: ConsoleStorageVolume, save: StorageSave): MenuPage {
    const menu = this, key = `${volume.id}:${save.id}`;
    this.loadHistory(volume, save);
    return {
      title: "Restore checkpoint",
      get text() { return menu.history.get(key) ? "The current save is kept as a checkpoint." : "Loading…"; },
      get entries(): MenuEntry[] {
        return (menu.history.get(key) ?? []).map((commit, index): MenuEntry => ({
          kind: "action", label: `${SaveMenu.when(commit.timestamp)} · ${index === 0 ? "Current" : OPERATIONS[commit.operation]}`,
          run: () => { if (index > 0) void menu.run("Restore checkpoint", async () => { await volume.saves.restore(save.id, commit.id); menu.loadHistory(volume, save); menu.load(volume); }); },
        }));
      },
    };
  }

  private savePage(volume: ConsoleStorageVolume, save: StorageSave): MenuPage {
    const menu = this;
    const current = () => menu.saves.has(volume.id) ? menu.saves.get(volume.id)!.find(item => item.id === save.id) : save;
    return {
      title: save.title,
      get text() {
        const latest = current();
        if (!latest) return "Deleted. Its checkpoints are kept.";
        return [latest.description, `${Math.max(1, Math.ceil(latest.byteLength / 1024)).toLocaleString()} KB`, `Modified ${SaveMenu.when(latest.modified)}`, `${latest.versions} checkpoint${latest.versions === 1 ? "" : "s"}`].filter(Boolean).join("\n");
      },
      get entries(): MenuEntry[] {
        if (!current()) return [];
        const targets = volume.kind === "battery" ? [] : (menu.volumes ?? []).filter(other => other.platform === volume.platform && other.kind === volume.kind && other.id !== volume.id);
        return [
          { kind: "submenu", label: "Restore checkpoint", open: () => menu.checkpointPage(volume, save) },
          ...targets.map((target): MenuEntry => ({ kind: "action", label: `Copy to ${SaveMenu.profile(target)}`, run: () => void menu.run("Copy save", () => volume.saves.copyTo(save.id, target).then(() => menu.load(target))) })),
          { kind: "submenu", label: "Delete", open: () => ({ title: `Delete ${save.title}?`, get text() { return current() ? "The save is removed from this profile. Its checkpoints are kept." : "Deleted."; }, get entries(): MenuEntry[] { return current() ? [{ kind: "action", label: "Delete", run: () => void menu.run("Delete save", () => volume.saves.delete(save.id).then(() => menu.load(volume))) }] : []; } }) },
        ];
      },
    };
  }

  private volumePage(volume: ConsoleStorageVolume): MenuPage {
    const menu = this;
    this.load(volume);
    return {
      title: SaveMenu.profile(volume),
      get text() {
        const saves = menu.saves.get(volume.id);
        return !saves ? "Loading…" : saves.length ? undefined : "No saves yet.";
      },
      get entries(): MenuEntry[] {
        return (menu.saves.get(volume.id) ?? []).map((save): MenuEntry => ({ kind: "submenu", label: save.title, open: () => menu.savePage(volume, save) }));
      },
    };
  }

  private platformPage(platform: string): MenuPage {
    const menu = this;
    return {
      title: window.Polymer.machine(platform)?.name ?? platform,
      get entries(): MenuEntry[] {
        return (menu.volumes ?? []).filter(volume => volume.platform === platform).map((volume): MenuEntry => ({ kind: "submenu", label: SaveMenu.profile(volume), open: () => menu.volumePage(volume) }));
      },
    };
  }

  page(): MenuPage {
    const menu = this;
    return {
      title: "Saves",
      get text() { return !menu.volumes ? "Loading…" : menu.volumes.length ? undefined : "Saves appear here after you play a game."; },
      get entries(): MenuEntry[] {
        return [...new Set((menu.volumes ?? []).map(volume => volume.platform))].map((platform): MenuEntry => ({ kind: "submenu", label: window.Polymer.machine(platform)?.name ?? platform, open: () => menu.platformPage(platform) }));
      },
    };
  }
}
