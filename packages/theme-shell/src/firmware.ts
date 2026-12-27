import type { ImportedKey } from "@polymer-fe/frontend";
import { platformName } from "@polymer-fe/frontend/platform";
import { SystemFilesController } from "@polymer-fe/frontend/system-files";
import type { MenuEntry, MenuPage } from "./menu";

export type FirmwareHost = Readonly<{
  refresh(): void;
  failed(title: string, error: unknown): void;
}>;

export class FirmwareMenu {
  private readonly controller = new SystemFilesController();
  private lastTitle = "Firmware and keys";

  constructor(private host: FirmwareHost) {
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

  private platformPage(platform: string): MenuPage {
    const menu = this;
    const files = () => menu.controller.files.find(entry => entry.platform === platform);
    return {
      get title() { return platformName(platform); },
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
        return removed ? [] : [{ kind: "action", label: "Remove", run: () => {
          menu.lastTitle = "Remove key";
          void menu.controller.removeKey(platform, key).then(ok => {
            if (ok) removed = true;
            menu.host.refresh();
          });
        } }];
      },
    };
  }

  page(): MenuPage {
    const menu = this;
    return {
      title: "Firmware and keys",
      closed: () => menu.stop(),
      get text() { return menu.controller.importing ? "Importing…" : undefined; },
      get entries(): MenuEntry[] {
        return [
          { kind: "action", label: "Import files", run: () => { menu.lastTitle = "Import failed"; void menu.controller.importFiles(); } },
          ...menu.controller.files.map((entry): MenuEntry => ({
            kind: "submenu",
            label: `${platformName(entry.platform)} (${[entry.firmware.length && `${entry.firmware.length} firmware`, entry.keys.length && `${entry.keys.length} ${entry.keys.length === 1 ? "key" : "keys"}`].filter(Boolean).join(", ")})`,
            open: () => menu.platformPage(entry.platform),
          })),
        ];
      },
    };
  }
}
