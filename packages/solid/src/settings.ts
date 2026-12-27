import { createMemo, refresh, createStore, reconcile, onSettled, createSignal, onCleanup } from "solid-js";
import { createResource } from "./state";
import type { ImportedKey, LibrarySource, ManagedControllerDevice, PlatformConfiguration, Plugin, PluginOption } from "@polymer-fe/frontend";
import { CredentialsController } from "@polymer-fe/frontend/credentials";
import { LibrarySourcesController } from "@polymer-fe/frontend/library-sources";
import { SystemFilesController, type PlatformSystemFiles } from "@polymer-fe/frontend/system-files";
import { UserInfoProvider } from "@polymer-fe/frontend/user-info";
import { android, systemKeyboard, setSystemKeyboard } from "@polymer-fe/frontend/platform";

export type { PlatformSystemFiles };

export function useSystemKeyboard(failed: (error: unknown) => void) {
  const [enabled, { mutate }] = createResource(systemKeyboard, { initialValue: android });
  const change = async (value: boolean) => {
    const previous = enabled();
    mutate(value);
    try { await setSystemKeyboard(value); }
    catch (error) { if (enabled() === value) mutate(previous); failed(error); }
  };
  return { enabled, change };
}

export function usePlugins(failed: (error: unknown) => void) {
  return createMemo(() => Promise.all([...window.Polymer.plugin.list()]
    .sort((a, b) => a.name.localeCompare(b.name))
    .map(async plugin => ({ plugin, options: await plugin.config() })))
    .catch(error => { failed(error); return []; }), { loadingValue: undefined });
}

export function usePluginOptions(plugin: Plugin, failed: (error: unknown) => void, initial?: readonly PluginOption[]) {
  const [options, setOptions] = createStore<{ -readonly [Key in keyof PluginOption]: PluginOption[Key] }[]>([...(initial ?? [])]);
  const [loading, setLoading] = createSignal(!initial);
  const [saving, setSaving] = createSignal<string | null>(null);
  onSettled(() => { if (!initial) void plugin.config().then(values => setOptions(reconcile([...values], "key")), failed).finally(() => setLoading(false)); });
  const configure = async (option: PluginOption, value: unknown) => {
    if (saving() !== null) return;
    setSaving(option.key);
    try {
      await plugin.configure(option.key, value);
      setOptions(items => { const item = items.find(entry => entry.key === option.key); if (item) item.value = value; });
    } catch (error) { failed(error); }
    finally { setSaving(null); }
  };
  return { options, loading, saving, configure };
}

export function useLibrarySources(failed: (error: unknown) => void) {
  const controller = new LibrarySourcesController();
  const [revision, setRevision] = createSignal(0);
  const bump = () => setRevision(value => value + 1);
  const onError = (event: Event) => failed((event as CustomEvent<unknown>).detail);
  onSettled(() => {
    controller.addEventListener("change", bump);
    controller.addEventListener("error", onError);
    void controller.start();
    return () => {
      controller.removeEventListener("change", bump);
      controller.removeEventListener("error", onError);
      controller.dispose();
    };
  });
  return {
    list: () => { revision(); return controller.sources; },
    migrators: controller.migrators,
    migrating: () => { revision(); return controller.migrating; },
    migrate: (plugin: Plugin) => controller.migrate(plugin),
    add: () => controller.add(),
    remove: (source: LibrarySource) => controller.remove(source.id),
    scan: (source: LibrarySource) => void controller.scan(source.id),
  };
}

export function importSystemFiles(library: { import(path: FileSystemHandle): Promise<void> }, failed: (error: unknown) => void): Promise<void> {
  return showOpenFilePicker({ multiple: true })
    .then(handles => Promise.all(handles.map(handle => library.import(handle))))
    .then(() => undefined, error => { if (!(error instanceof DOMException && error.name === "AbortError")) failed(error); });
}

export function useSystemFiles(failed: (error: unknown) => void) {
  const controller = new SystemFilesController();
  const [revision, setRevision] = createSignal(0);
  const bump = () => setRevision(value => value + 1);
  const onError = (event: Event) => failed((event as CustomEvent<unknown>).detail);
  onSettled(() => {
    controller.addEventListener("change", bump);
    controller.addEventListener("error", onError);
    void controller.start();
    return () => {
      controller.removeEventListener("change", bump);
      controller.removeEventListener("error", onError);
      controller.dispose();
    };
  });
  return {
    files: () => { revision(); return controller.files; },
    importing: () => { revision(); return controller.importing; },
    importFiles: () => controller.importFiles(),
    remove: (platform: string, key: ImportedKey) => void controller.removeKey(platform, key),
  };
}

export function usePlatformConfigurations(failed: (error: unknown) => void) {
  const platforms = window.Polymer.configuration.platforms;
  const [list, { mutate }] = createResource(() => platforms.list());
  const choose = (platform: PlatformConfiguration, emulator: string | null) => void platforms.update(platform.platform, { emulator: emulator || null })
    .then(updated => mutate(entries => entries?.map(entry => entry.platform === updated.platform ? updated : entry)), failed);
  return { platforms: list, choose };
}

export function useControllerDevices() {
  const controllers = window.Polymer.controllers;
  const [devices, setDevices] = createSignal<readonly ManagedControllerDevice[]>(controllers.devices);
  onSettled(() => {
    const changed = () => setDevices([...controllers.devices]);
    for (const event of ["statechange", "playerchange"]) controllers.addEventListener(event, changed);
    return () => { for (const event of ["statechange", "playerchange"]) controllers.removeEventListener(event, changed); };
  });
  return devices;
}

export function useUserInfo() {
  const provider = new UserInfoProvider(window.Polymer.credentials);
  const profile = createMemo(() => provider.current().catch(() => null), { loadingValue: null });
  onCleanup(provider.onChange(() => refresh(profile)));
  return profile;
}

export function useUserInfoProviders(failed: (error: unknown) => void) {
  const provider = new UserInfoProvider(window.Polymer.credentials);
  const available = createMemo(() => provider.available().catch(() => []), { loadingValue: [] });
  const current = createMemo(() => provider.current().catch(() => null), { loadingValue: null });
  onCleanup(provider.onChange(() => { refresh(available); refresh(current); }));
  return {
    provides: (id: string) => available()?.some(profile => profile.credential === id) ?? false,
    shown: (id: string) => current()?.credential === id,
    choose: (id: string) => void provider.choose(id).catch(failed),
  };
}

export function useCredentials(failed: (error: unknown) => void) {
  const controller = new CredentialsController();
  const [revision, setRevision] = createSignal(0);
  const bump = () => setRevision(value => value + 1);
  const onError = (event: Event) => failed((event as CustomEvent<unknown>).detail);
  onSettled(() => {
    controller.addEventListener("change", bump);
    controller.addEventListener("error", onError);
    controller.start();
    return () => {
      controller.removeEventListener("change", bump);
      controller.removeEventListener("error", onError);
      controller.dispose();
    };
  });
  return {
    accounts: () => { revision(); return controller.accounts; },
    busy: () => { revision(); return controller.busy; },
    login: (id: string) => void controller.login(id),
    logout: (id: string) => void controller.logout(id),
  };
}
