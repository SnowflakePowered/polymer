import { onSettled, createSignal, type Accessor } from "solid-js";
import { createResource } from "./state";
import type { Job } from "@polymer-fe/frontend";
import { JobRegistry } from "@polymer-fe/frontend/jobs";
import { PluginIconCache } from "@polymer-fe/frontend/plugins";

export const active = JobRegistry.active;
export const pending = JobRegistry.pending;

export function usePluginIcon(id: Accessor<string | undefined>) {
  const [icon] = createResource(id, id => PluginIconCache.load(id));
  return icon;
}

export function useJobs() {
  const registry = JobRegistry.shared();
  const [jobs, setJobs] = createSignal<Job[]>(registry.list);
  onSettled(() => {
    const changed = () => setJobs(registry.list);
    registry.addEventListener("change", changed);
    const release = registry.retain();
    changed();
    return () => {
      registry.removeEventListener("change", changed);
      release();
    };
  });
  return jobs;
}

export function useJobActions(failed: (error: unknown) => void) {
  const registry = JobRegistry.shared();
  const [busy, setBusy] = createSignal<string | null>(null);
  const run = (id: string, work: () => Promise<unknown>) => {
    if (busy() !== null) return;
    setBusy(id);
    void work().catch(failed).finally(() => setBusy(null));
  };
  return {
    busy,
    cancel: (id: string) => run(id, () => registry.cancel(id)),
    retry: (id: string) => run(id, () => registry.retry(id)),
    dismiss: (id: string) => run(id, () => registry.dismiss(id)),
  };
}
