import { createTrackedEffect, createSignal, onSettled } from "solid-js";
import { createStore, reconcile } from "@polymer-fe/solid/solid2";
import type { Job, PluginPackage, PluginPermission } from "@polymer-fe/frontend";

export type Review = {
  title: string;
  message: string;
  action: string;
  permissions?: readonly PluginPermission[];
  danger?: boolean;
  accept(): void;
};

export function usePackages() {
  const api = window.Polymer.plugin.packages;
  const [items, setItems] = createStore<PluginPackage[]>([]);
  const [busy, setBusy] = createSignal("");
  const [notice, setNotice] = createSignal("");
  const [error, setError] = createSignal("");
  const [review, setReview] = createSignal<Review>();
  const [progress, setProgress] = createSignal<Job>();
  let revision = 0, disposed = false, changedDuringAction = false;
  createTrackedEffect(() => {
    if (!notice()) return;
    const timer = setTimeout(() => setNotice(""), 4000);
    return () => clearTimeout(timer);
  });
  const fail = (reason: unknown) => {
    if ((reason as Error)?.name !== "AbortError") setError(reason instanceof Error ? reason.message : String(reason));
  };
  const load = async (refresh = false, owner?: string) => {
    const request = ++revision;
    const result = refresh ? await api.refresh(owner ? { owner } : undefined) : await api.list();
    if (disposed || request !== revision) return;
    const rows = owner ? [...items.filter(item => item.owner !== owner), ...result] : [...result];
    setItems(reconcile(rows.sort((a, b) => a.name.localeCompare(b.name)), { key: "id" }));
  };
  const run = async (label: string, operation: () => Promise<string | void>, reload = true) => {
    if (busy() || disposed) return;
    setError(""); setNotice(""); setBusy(label);
    changedDuringAction = false;
    try { setNotice(await operation() || ""); }
    catch (reason) { fail(reason); }
    finally {
      if ((reload || changedDuringAction) && !disposed) await load().catch(fail);
      setBusy("");
    }
  };
  const refresh = (owner?: string) => run("Checking for updates…", async () => {
    await load(true, owner);
    return owner ? "Resources refreshed." : "Catalog refreshed.";
  }, false);
  onSettled(() => {
    const changed = () => {
      if (busy()) changedDuringAction = true;
      else void load().catch(fail);
    };
    api.addEventListener("change", changed);
    void run("Loading plugins…", load, false).then(() => refresh());
    return () => { disposed = true; ++revision; api.removeEventListener("change", changed); };
  });

  const updateAll = () => setReview({
    title: "Update all?", action: "Update all",
    message: "Update installed plugins and resources, including those with automatic updates off. Items that need new permissions will wait for review.",
    accept: () => void run("Updating plugins and resources…", async () => {
      const updated = await api.update();
      return updated.length ? `Updated ${updated.length} ${updated.length === 1 ? "item" : "items"}.` : "No updates were installed.";
    }),
  });
  const installPackage = async (item: PluginPackage) => {
    if (!item.owner) return api.install(item.id);
    let root: string | undefined;
    const changed = (event: Event) => {
      const job = (event as CustomEvent<Job>).detail;
      if (job.subject.pluginId !== item.owner) return;
      if (job.kind === "plugin" && job.title === "Installing " + item.name) root = job.id;
      if (root && job.parent === root && (job.kind === "download" || job.kind === "extract")) setProgress(job);
    };
    window.Polymer.jobs.addEventListener("jobchange", changed);
    try { await api.install(item.id); }
    finally {
      window.Polymer.jobs.removeEventListener("jobchange", changed);
      setProgress(undefined);
    }
  };
  const install = (item: PluginPackage) => run("Checking permissions…", async () => {
    const version = item.latest;
    const permissions = await api.permissions(item.id);
    const action = item.installed ? "Update" : "Install";
    setReview({
      title: `${action} ${item.name}?`, action: permissions.length ? "Allow and " + action.toLowerCase() : action, permissions,
      message: [version, item.repository, item.executable && "Contains native code."].filter(Boolean).join(" · "),
      accept: () => void run(item.installed ? "Updating…" : "Installing…", async () => {
        if (!items.some(row => row.id === item.id && row.latest === version)) throw new Error("The listing changed. Review the latest version before installing.");
        await installPackage(item);
        return item.class === "theme" ? "Installed. Reload the theme to use the new version." : `${item.name} installed.`;
      }),
    });
  }, false);
  const remove = (item: PluginPackage) => setReview({
    title: `Remove ${item.name}?`, action: "Remove", danger: true,
    message: item.kind === "plugin" ? "Plugin settings and saved data will be kept." : "This removes the installed resource from this device.",
    accept: () => void run("Removing…", async () => {
      await api.remove(item.id);
      return `${item.name} removed.`;
    }),
  });
  const importFile = (owner?: string, folder = false) => run("Opening…", async () => {
    const source = folder ? await showDirectoryPicker() : (await showOpenFilePicker({
      types: [owner ? { description: "Resource archive", accept: { "application/zip": [".zip"] } }
        : { description: "Signed Polymer plugin", accept: { "application/octet-stream": [".asar"] } }],
    }))[0];
    if (!source || disposed) return;
    const allow = !owner && source.kind === "file" ? await api.permissions(source) : [];
    const submit = (replace: boolean) => run("Importing…", async () => {
      try {
        const row = owner ? await api.import(owner, source, { replace })
          : source.kind === "file" && await api.import(source, { replace, allow });
        if (!row) return;
        return `${row.name} imported.`;
      } catch (reason) {
        if (replace || !String(reason).includes("already installed")) throw reason;
        setReview({ title: "Replace installed item?", message: String(reason), action: "Replace", danger: true, accept: () => void submit(true) });
      }
    });
    setReview({ title: `Import ${source.name}?`, message: owner ? "Import this resource from your device." : "Install this signed plugin from your device.",
      permissions: allow, action: allow.length ? "Allow and install" : "Import", accept: () => void submit(false) });
  }, false);
  return { items, busy, progress, notice, error, review, setReview, refresh, install, updateAll, remove, importFile,
    autoUpdate: (item: PluginPackage, enabled: boolean) => run("Saving…", () => api.setAutoUpdate(item.id, enabled)),
  };
}
