import type { ConsoleStorageVolume, StorageSave, StorageSaveCommit } from "@polymer-fe/frontend";
import { formatBytes } from "@polymer-fe/frontend/format";
import { platformName } from "@polymer-fe/frontend/platform";
import { BatteryProfile, type SaveVolume, SaveLibrary, SAVE_OPERATIONS } from "@polymer-fe/frontend/saves";
import type { MenuEntry, MenuPage } from "./menu";


export type SaveHost = Readonly<{
  refresh(): void;
  name(submit: (name: string) => void): void;
  failed(title: string, error: unknown): void;
}>;

export class SaveMenu {
  private volumes: SaveVolume[] | null = null;
  private saves = new Map<string, StorageSave[]>();
  private history = new Map<string, StorageSaveCommit[]>();

  constructor(private host: SaveHost) {
    void this.run("Saves", async () => { this.volumes = await SaveLibrary.volumes(); });
  }

  private static when(timestamp: string) {
    return new Date(timestamp).toLocaleString(undefined, { year: "numeric", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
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
    void this.run("Saves", async () => { this.saves.set(volume.id, await SaveLibrary.saves(volume)); });
  }

  private loadHistory(volume: ConsoleStorageVolume, save: StorageSave) {
    const key = `${volume.id}:${save.id}`;
    this.history.delete(key);
    void this.run("Checkpoints", async () => { this.history.set(key, await SaveLibrary.history(volume, save.id)); });
  }

  private checkpointPage(volume: ConsoleStorageVolume, save: StorageSave): MenuPage {
    const menu = this, key = `${volume.id}:${save.id}`;
    this.loadHistory(volume, save);
    return {
      title: "Restore checkpoint", detail: true,
      get text() { return menu.history.get(key) ? "The current save is kept as a checkpoint." : "Loading…"; },
      get entries(): MenuEntry[] {
        return (menu.history.get(key) ?? []).map((commit, index): MenuEntry => ({
          kind: "action", label: `${SaveMenu.when(commit.timestamp)} · ${index === 0 ? "Current" : SAVE_OPERATIONS[commit.operation]}`,
          run: () => { if (index > 0) void menu.run("Restore checkpoint", async () => { await volume.saves.restore(save.id, commit.id); menu.loadHistory(volume, save); menu.load(volume); }); },
        }));
      },
    };
  }

  private savePage(volume: ConsoleStorageVolume, save: StorageSave): MenuPage {
    const menu = this;
    const current = () => menu.saves.has(volume.id) ? menu.saves.get(volume.id)!.find(item => item.id === save.id) : save;
    return {
      title: save.title, icon: save.icon, detail: true,
      get text() {
        const latest = current();
        if (!latest) return "Deleted. Its checkpoints are kept.";
        return [latest.description, formatBytes(latest.byteLength), `Modified ${SaveMenu.when(latest.modified)}`, `${latest.versions} checkpoint${latest.versions === 1 ? "" : "s"}`].filter(Boolean).join("\n");
      },
      get entries(): MenuEntry[] {
        if (!current()) return [];
        const targets = volume.kind === "battery" ? [] : (menu.volumes ?? []).filter(other => other.kind !== "battery").filter(other => other.platform === volume.platform && other.kind === volume.kind && other.id !== volume.id);
        return [
          { kind: "submenu", label: "Restore checkpoint", open: () => menu.checkpointPage(volume, save) },
          ...targets.map((target): MenuEntry => ({ kind: "action", label: `Copy to ${SaveLibrary.profileName(target)}`, run: () => void menu.run("Copy save", () => volume.saves.copyTo(save.id, target).then(() => menu.load(target))) })),
          { kind: "submenu", label: "Delete", open: () => ({ title: `Delete ${save.title}?`, get text() { return current() ? "The save is removed from this profile. Its checkpoints are kept." : "Deleted."; }, get entries(): MenuEntry[] { return current() ? [{ kind: "action", label: "Delete", run: () => void menu.run("Delete save", () => volume.saves.delete(save.id).then(() => menu.load(volume))) }] : []; } }) },
        ];
      },
    };
  }

  private volumePage(volume: ConsoleStorageVolume): MenuPage {
    const menu = this;
    this.load(volume);
    return {
      title: SaveLibrary.profileName(volume), detail: true,
      get text() {
        const saves = menu.saves.get(volume.id);
        return !saves ? "Loading…" : saves.length ? undefined : "No saves yet.";
      },
      get entries(): MenuEntry[] {
        return (menu.saves.get(volume.id) ?? []).map((save): MenuEntry => ({ kind: "submenu", label: save.title, icon: save.icon, open: () => menu.savePage(volume, save) }));
      },
    };
  }

  private batteryPage(volume: BatteryProfile, volumes: SaveVolume[]): MenuPage {
    const menu = this;
    void menu.run("Select profile", async () => {
      await BatteryProfile.select(volume);
      for (const item of volumes) if (item.kind === "battery") item.active = item === volume;
    });
    for (const member of volume.members) menu.load(member);
    return {
      title: volume.label, detail: true,
      get text() {
        if (volume.members.some(member => !menu.saves.has(member.id))) return "Loading…";
        return volume.members.some(member => menu.saves.get(member.id)?.length) ? undefined : "No saves yet.";
      },
      get entries(): MenuEntry[] {
        return volume.members.flatMap(member => (menu.saves.get(member.id) ?? []).map((save): MenuEntry => ({
          kind: "submenu", label: save.title, icon: save.icon, open: () => menu.savePage(member, save),
        })));
      },
    };
  }

  private platformPage(platform: string): MenuPage {
    const menu = this;
    return {
      title: platformName(platform), detail: true,
      get entries(): MenuEntry[] {
        const volumes = (menu.volumes ?? []).filter(volume => volume.platform === platform);
        const entries = volumes.map((volume): MenuEntry => {
          if (volume.kind !== "battery") return { kind: "submenu", label: SaveLibrary.profileName(volume), open: () => menu.volumePage(volume) };
          return { kind: "submenu", label: volume.label + (volume.active ? " · Active" : ""), open: () => menu.batteryPage(volume, volumes) };
        });
        if (volumes.some(v => v.kind === "battery")) entries.push({ kind: "action", label: "Add profile", run: () => menu.host.name(name => {
          void menu.run("New profile", async () => {
            await BatteryProfile.create(platform, name);
            menu.volumes = await SaveLibrary.volumes();
          });
        }) });
        return entries;
      },
    };
  }

  page(): MenuPage {
    const menu = this;
    return {
      title: "Saves", detail: true,
      get text() { return !menu.volumes ? "Loading…" : menu.volumes.length ? undefined : "Saves appear here after you play a game."; },
      get entries(): MenuEntry[] {
        return [...new Set((menu.volumes ?? []).map(volume => volume.platform))].map((platform): MenuEntry => ({ kind: "submenu", label: platformName(platform), platform, open: () => menu.platformPage(platform) }));
      },
    };
  }
}
