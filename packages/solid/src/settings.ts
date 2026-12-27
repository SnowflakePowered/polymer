import { createStore, reconcile, onSettled, createSignal, onCleanup } from "solid-js";
import { createResource } from "./state";
import type { FirmwareDescription, ImportedKey, Job, LibrarySource, ManagedControllerDevice, PlatformConfiguration, Plugin, PluginOption } from "@polymer-fe/frontend";
import { UserInfoProvider } from "@polymer-fe/frontend/user-info";
import { android, systemKeyboard, setSystemKeyboard } from "@polymer-fe/frontend/platform";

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
  const [plugins] = createResource(() => Promise.all([...window.Polymer.plugin.list()]
    .sort((a, b) => a.name.localeCompare(b.name))
    .map(async plugin => ({ plugin, options: await plugin.config() })))
    .catch(error => { failed(error); return []; }));
  return plugins;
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
  const sources = window.Polymer.library.sources;
  const [list, setList] = createSignal<readonly LibrarySource[]>([]);
  const [migrating, setMigrating] = createSignal<string | null>(null);
  const migrators = window.Polymer.plugin.list().filter(plugin => plugin.class === "migration");
  onSettled(() => {
    void sources.list().then(setList, failed);
    const changed = (event: Event) => setList((event as CustomEvent<readonly LibrarySource[]>).detail);
    sources.addEventListener("change", changed);
    return () => sources.removeEventListener("change", changed);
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

/** Imports the BIOS, firmware and key files the user picks through `library`, which tells each kind apart. */
export function importSystemFiles(library: { import(path: FileSystemHandle): Promise<void> }, failed: (error: unknown) => void): Promise<void> {
  return showOpenFilePicker({ multiple: true })
    .then(handles => Promise.all(handles.map(handle => library.import(handle))))
    .then(() => undefined, error => { if (!(error instanceof DOMException && error.name === "AbortError")) failed(error); });
}

export type PlatformSystemFiles = Readonly<{ platform: string; firmware: readonly FirmwareDescription[]; keys: readonly ImportedKey[] }>;

/** The BIOS, firmware and keys installed for each platform, refreshed as imports complete and keys change. */
export function useSystemFiles(failed: (error: unknown) => void) {
  const library = window.Polymer.library;
  const load = async (): Promise<PlatformSystemFiles[]> => {
    const [firmware, keys] = await Promise.all([library.firmware.platforms(), library.keys.platforms()]);
    const platforms = [...new Set([...firmware, ...keys])].sort();
    return Promise.all(platforms.map(async platform => ({
      platform,
      firmware: firmware.includes(platform) ? await library.firmware.list(platform) : [],
      keys: keys.includes(platform) ? await library.keys.list(platform) : [],
    })));
  };
  const [files, { refetch }] = createResource(() => load().catch(error => { failed(error); return []; }));
  const refresh = () => void refetch();
  const jobChanged = (event: Event) => {
    const job = (event as CustomEvent<Job>).detail;
    if (job.kind === "import" && job.state === "completed") refresh();
  };
  onSettled(() => {
    library.addEventListener("contentchange", refresh);
    window.Polymer.jobs.addEventListener("jobchange", jobChanged);
    return () => {
      library.removeEventListener("contentchange", refresh);
      window.Polymer.jobs.removeEventListener("jobchange", jobChanged);
    };
  });
  return {
    files,
    remove: (platform: string, key: ImportedKey) => void library.keys.remove(platform, key.namespace, key.id).catch(failed),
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

/** The account themes show as the user, refreshed when the user signs in or out or picks another account. */
export function useUserInfo() {
  const provider = new UserInfoProvider(window.Polymer.credentials);
  const [version, setVersion] = createSignal(0);
  onCleanup(provider.onChange(() => setVersion(value => value + 1)));
  const [profile] = createResource(version, () => provider.current());
  return profile;
}

/** Signed-in accounts that provide user info, the one themes show, and a way to pick another. */
export function useUserInfoProviders(failed: (error: unknown) => void) {
  const provider = new UserInfoProvider(window.Polymer.credentials);
  const [version, setVersion] = createSignal(0);
  onCleanup(provider.onChange(() => setVersion(value => value + 1)));
  const [available] = createResource(version, () => provider.available());
  const [current] = createResource(version, () => provider.current());
  return {
    provides: (id: string) => available()?.some(profile => profile.credential === id) ?? false,
    shown: (id: string) => current()?.credential === id,
    choose: (id: string) => void provider.choose(id).catch(failed),
  };
}

export function useCredentials(failed: (error: unknown) => void) {
  const credentials = window.Polymer.credentials;
  const [accounts, setAccounts] = createSignal(credentials.list());
  const [busy, setBusy] = createSignal<string | null>(null);
  const refresh = () => setAccounts(credentials.list());
  onSettled(() => {
    credentials.addEventListener("change", refresh);
    return () => credentials.removeEventListener("change", refresh);
  });
  const run = (id: string, action: (id: string) => Promise<void>) => {
    setBusy(id);
    void action(id)
      .catch(error => { if (!String(error instanceof Error ? error.message : error).includes("closed before logging in")) failed(error); })
      .finally(() => { setBusy(null); refresh(); });
  };
  return { accounts, busy, login: (id: string) => run(id, id => credentials.login(id)), logout: (id: string) => run(id, id => credentials.logout(id)) };
}
