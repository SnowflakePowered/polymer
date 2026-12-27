import type { CredentialSummary, Plugin, PluginOption, PluginPackage } from "@polymer-fe/frontend";
import { CredentialsController } from "@polymer-fe/frontend/credentials";
import { errorMessage } from "@polymer-fe/frontend/format";
import type { MenuEntry, MenuPage } from "@polymer-fe/theme-shell/menu";
import { Settings } from "./settings";

export type IntegrationHost = {
  refresh(): void;
  back(): void;
  edit(label: string, value: string, submit: (text: string) => void): void;
  report(label: string, message: string, failed?: boolean): void;
};

export class Integrations {
  constructor(private host: IntegrationHost) {}

  entries(): MenuEntry[] {
    return [
      { kind: "submenu", label: "Accounts", open: () => this.accounts() },
      { kind: "submenu", label: "Plugins", open: () => new Plugins(this.host).page() },
    ];
  }

  private accounts(): MenuPage {
    const controller = new CredentialsController();
    let activeDisplay = "Account";
    const refresh = () => this.host.refresh();
    const errored = (event: Event) => this.host.report(activeDisplay, errorMessage((event as CustomEvent<unknown>).detail), true);
    controller.addEventListener("change", refresh);
    controller.addEventListener("error", errored);
    controller.start();
    const service = this;
    return {
      title: "Accounts",
      get entries() {
        const items = controller.accounts;
        if (!items.length) return [{ kind: "action" as const, label: "No accounts available", run: refresh }];
        return items.map(account => service.account(controller, account, display => { activeDisplay = display; }));
      },
      closed: () => {
        controller.removeEventListener("change", refresh);
        controller.removeEventListener("error", errored);
        controller.dispose();
      },
    };
  }

  private account(controller: CredentialsController, account: CredentialSummary, setDisplay: (display: string) => void): MenuEntry {
    const { id, status, display, username } = account;
    const signedIn = status === "active";
    const action = signedIn ? "Sign out" : status === "expired" ? "Sign in again" : "Sign in";
    const run = async () => {
      if (controller.busy) return;
      setDisplay(display);
      const before = controller.accounts.find(item => item.id === id)?.status;
      if (signedIn) await controller.logout(id);
      else await controller.login(id);
      if (controller.accounts.find(item => item.id === id)?.status !== before) this.host.back();
    };
    return { kind: "submenu", label: display + "  ·  " + (signedIn ? username || "Signed in" : action), open: () => ({
      title: display, text: signedIn ? "Signed in" + (username ? " as " + username : "") : "Connect your " + display + " account.",
      get entries() { return [{ kind: "action" as const, label: controller.busy === id ? "Please wait…" : action, run }]; },
    }) };
  }
}

class Plugins {
  private packages = window.Polymer.plugin.packages;
  private rows: readonly PluginPackage[] = [];
  private busy = "";
  private revision = 0;
  private changed = () => { if (!this.busy) void this.load(false); };

  constructor(private host: IntegrationHost) {}

  page(): MenuPage {
    const manager = this;
    this.packages.addEventListener("change", this.changed);
    void this.load(false);
    return {
      title: "Plugins",
      get entries() { return manager.entries(); },
      closed: () => this.packages.removeEventListener("change", this.changed),
    };
  }

  private async load(refresh: boolean) {
    const request = ++this.revision;
    try {
      const rows = await (refresh ? this.packages.refresh() : this.packages.list());
      if (request === this.revision) this.rows = rows;
    } catch (error) {
      this.host.report("Plugins", String(error), true);
    }
    this.host.refresh();
  }

  private async run(title: string, action: () => Promise<unknown>) {
    if (this.busy) return;
    this.busy = title;
    this.host.refresh();
    try {
      await action();
      await this.load(false);
    } catch (error) {
      if ((error as Error).name !== "AbortError") this.host.report(title, String(error), true);
    } finally {
      this.busy = "";
      this.host.refresh();
    }
  }

  private entries(): MenuEntry[] {
    const plugins = this.rows.filter(row => row.kind === "plugin");
    const installed = plugins.filter(item => item.installed || item.loaded);
    const updates = plugins.filter(item => item.updateAvailable);
    return [
      Settings.section("Installed  ·  " + installed.length, () => this.list(row => row.kind === "plugin" && !!(row.installed || row.loaded))),
      Settings.section("Available  ·  " + (plugins.length - installed.length), () => this.list(row => row.kind === "plugin" && !row.installed && !row.loaded)),
      Settings.section("Updates  ·  " + updates.length, () => this.list(row => row.kind === "plugin" && row.updateAvailable)),
      { kind: "action", label: this.busy || "Refresh catalog", run: () => this.run("Refreshing…", () => this.load(true)) },
      { kind: "submenu", label: "Install signed plugin", open: () => this.review() },
      { kind: "submenu", label: "Update all", open: () => this.confirm("Update all", "Install available updates that require no new permissions?", () => this.packages.update()) },
    ];
  }

  private list(filter: (item: PluginPackage) => boolean): MenuEntry[] {
    const rows = this.rows.filter(filter).sort((a, b) => a.name.localeCompare(b.name));
    if (!rows.length) return [{ kind: "action", label: this.busy || "Refresh catalog", run: () => this.run("Refreshing…", () => this.load(true)) }];
    return rows.map(item => ({ kind: "submenu" as const, pluginId: item.kind === "plugin" ? item.id : undefined, label: item.name + "  ·  " + (item.installed ?? item.loaded ?? item.latest ?? item.class),
      open: () => this.detail(item) }));
  }

  private detail(initial: PluginPackage): MenuPage {
    const manager = this;
    const plugin = initial.kind === "plugin" ? window.Polymer.plugin.get(initial.id) : undefined;
    let options: readonly PluginOption[] = [];
    const load = async () => {
      if (plugin) options = await plugin.config();
      this.host.refresh();
    };
    void load().catch(error => this.host.report(initial.name, String(error), true));
    return {
      title: initial.name,
      get entries() {
        const item = manager.rows.find(row => row.id === initial.id);
        if (!item) return [{ kind: "action" as const, label: "Removed", run: manager.host.back }];
        const entries = manager.actions(item);
        if (plugin) {
          if (window.Polymer.machine(plugin.id)) entries.push({ kind: "action", label: "Check emulator files",
            run: () => manager.run("Checking…", () => plugin.updateContents()) });
          for (const option of options) entries.push(manager.configure(plugin, option, load));
          for (const cache of Object.values(plugin.caches)) entries.push({ kind: "submenu", label: "Clear " + cache.label,
            open: () => manager.confirm("Clear cache", "Clear " + cache.label + "?", () => cache.clear()) });
        }
        return entries;
      },
    };
  }

  private actions(item: PluginPackage): MenuEntry[] {
    const entries: MenuEntry[] = [{
      kind: "submenu", label: this.busy || (item.external ? "External plugin" : item.installed ? "Installed  ·  " + item.installed : "Version  ·  " + item.latest),
      open: () => ({ title: item.name, text: [item.description, item.authors.join(", "), item.repository, item.class].filter(Boolean).join("\n"),
        entries: [{ kind: "action", label: "Back", run: this.host.back }] }),
    }];
    if (!item.external && item.latest && (!item.installed || item.updateAvailable)) {
      entries.push({ kind: "submenu", label: item.installed ? "Update to " + item.latest : "Install", open: () => this.review(item) });
    }
    if (item.hasResources) {
      entries.push(Settings.section("Resources", () => this.list(row => row.owner === item.id)));
      if (item.canImport) for (const folder of [false, true]) {
        entries.push({ kind: "action", label: folder ? "Import resource folder" : "Import resource archive",
          run: () => this.run("Importing…", async () => {
            const source = folder ? await showDirectoryPicker() : (await showOpenFilePicker())[0];
            if (source) await this.packages.import(item.id, source);
          }) });
      }
    }
    if (item.installed && !item.external) {
      if (item.kind === "plugin" || item.managed && item.latest) entries.push(Settings.toggle("Automatic updates", item.autoUpdate,
        enabled => void this.run("Saving…", () => this.packages.setAutoUpdate(item.id, enabled))));
      if (item.id !== "silk") entries.push({ kind: "submenu", label: "Remove", open: () =>
        this.confirm("Remove", "Remove " + item.name + "?", () => this.packages.remove(item.id)) });
    }
    return entries;
  }

  private configure(plugin: Plugin, option: PluginOption, reload: () => Promise<void>): MenuEntry {
    const save = (value: unknown) => void this.run("Saving…", async () => {
      await plugin.configure(option.key, value);
      await reload();
    });
    if (option.choices.length) return {
      kind: "choice", label: option.display, value: JSON.stringify(option.value),
      choices: option.choices.map(row => ({ label: row.label, value: JSON.stringify(row.value) })),
      change: value => save(JSON.parse(value)),
    };
    if (typeof option.default === "boolean") return Settings.toggle(option.display, !!option.value, save);
    return { kind: "action", label: option.display + "  ·  " + String(option.value ?? ""), run: () =>
      this.host.edit(option.display, String(option.value ?? ""), value => {
        if (typeof option.default !== "number") return save(value);
        if (value.trim() && Number.isFinite(Number(value))) save(Number(value));
        else this.host.report(option.display, "Enter a number.", true);
      }) };
  }

  private confirm(title: string, text: string, run: () => Promise<unknown>): MenuPage {
    return { title, text, entries: [
      { kind: "action", label: "Cancel", run: this.host.back },
      { kind: "action", label: title, run: () => { this.host.back(); void this.run(title, run); } },
    ] };
  }

  private review(item?: PluginPackage): MenuPage {
    let active = true;
    const entries: MenuEntry[] = [{ kind: "action", label: "Cancel", run: this.host.back }];
    const prepare = async () => {
      const source = item?.id ?? (await showOpenFilePicker({ types: [{ description: "Signed Polymer plugin",
        accept: { "application/octet-stream": [".asar"] } }] }))[0];
      if (!source || !active) return;
      const permissions = await this.packages.permissions(source);
      if (!active) return;
      for (const { kind, value } of permissions) entries.push({ kind: "submenu", label: kind + "  ·  " + value,
        open: () => ({ title: kind, text: value, entries: [{ kind: "action", label: "Back", run: this.host.back }] }) });
      const name = typeof source === "string" ? item!.name : source.name;
      entries.push({ kind: "action", label: (permissions.length ? "Allow and install " : "Install ") + name, run: () => {
        this.host.back();
        void this.run("Installing " + name, async () => {
          if (typeof source === "string") await this.packages.install(source);
          else await this.packages.import(source, { allow: permissions });
          this.host.report(name, "Installed");
        });
      } });
      this.host.refresh();
    };
    void prepare().catch(error => {
      if (!active) return;
      this.host.back();
      if ((error as Error).name !== "AbortError") this.host.report("Install plugin", String(error), true);
    });
    return { title: "Review permissions", entries, closed: () => { active = false; } };
  }
}
