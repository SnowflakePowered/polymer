import { createResource, createSignal, onCleanup, onMount } from "solid-js";
import type { LibrarySource, PlatformConfiguration, Plugin } from "@polymer-fe/frontend";

export function useLibrarySources(failed: (error: unknown) => void) {
  const sources = window.Polymer.library.sources;
  const [list, setList] = createSignal<readonly LibrarySource[]>([]);
  const [migrating, setMigrating] = createSignal<string | null>(null);
  const migrators = window.Polymer.plugin.list().filter(plugin => plugin.class === "migration");
  onMount(() => {
    void sources.list().then(setList, failed);
    const changed = (event: Event) => setList((event as CustomEvent<readonly LibrarySource[]>).detail);
    sources.addEventListener("change", changed);
    onCleanup(() => sources.removeEventListener("change", changed));
  });
  const settle = (work: Promise<unknown>) => work
    .then(() => sources.list())
    .then(next => { setList(next); return true; }, error => {
      if (!(error instanceof DOMException && error.name === "AbortError")) failed(error);
      return false;
    });
  const migrate = async (plugin: Plugin) => {
    if (migrating() !== null) return false;
    return settle(showDirectoryPicker().then(folder => { setMigrating(plugin.id); return window.Polymer.library.migrate(plugin.id, folder); }))
      .finally(() => setMigrating(null));
  };
  return {
    list,
    migrators,
    migrating,
    migrate,
    add: () => settle(showDirectoryPicker().then(folder => sources.add(folder))),
    remove: (source: LibrarySource) => settle(sources.remove(source.id)),
    scan: (source: LibrarySource) => void sources.scan(source.id).catch(failed),
  };
}

export function usePlatformConfigurations(failed: (error: unknown) => void) {
  const platforms = window.Polymer.configuration.platforms;
  const [list, { mutate }] = createResource(() => platforms.list());
  const choose = (platform: PlatformConfiguration, emulator: string | null) => void platforms.update(platform.platform, { emulator: emulator || null })
    .then(updated => mutate(entries => entries?.map(entry => entry.platform === updated.platform ? updated : entry)), failed);
  return { platforms: list, choose };
}
