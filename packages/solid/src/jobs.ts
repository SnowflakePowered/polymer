import { createResource, onSettled } from "#runtime";
import { createSignal, type Accessor } from "solid-js";
import type { Job } from "@polymer-fe/frontend";

export const active = (job: Job) => job.state === "running";
export const pending = (job: Job) => job.state === "queued" || job.state === "paused";

const pluginIcons = new Map<string, Promise<string | null>>();

export function usePluginIcon(id: Accessor<string | undefined>) {
  const [icon] = createResource(id, id => {
    let pending = pluginIcons.get(id);
    if (!pending) {
      const plugin = window.Polymer.plugin.get(id);
      if (!plugin) return null;
      pending = plugin.icon().catch(() => { pluginIcons.delete(id); return null; });
      pluginIcons.set(id, pending);
    }
    return pending;
  });
  return icon;
}

export function useJobs() {
  const [jobs, setJobs] = createSignal<Job[]>([]);
  onSettled(() => {
    const changed = (event: Event) => {
      const job = (event as CustomEvent<Job>).detail;
      setJobs(list => [job, ...list.filter(item => item.id !== job.id)].sort((a, b) => b.createdAt - a.createdAt));
    };
    window.Polymer.jobs.addEventListener("jobchange", changed);
    void window.Polymer.jobs.list().then(listed => setJobs(current => {
      const known = new Map(current.map(job => [job.id, job]));
      return [...listed.filter(job => !known.has(job.id)), ...current].sort((a, b) => b.createdAt - a.createdAt);
    })).catch(() => {});
    return () => window.Polymer.jobs.removeEventListener("jobchange", changed);
  });
  return jobs;
}
