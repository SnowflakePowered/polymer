import { For, Index, Show, createResource, createSignal, onCleanup, onMount, type JSX } from "solid-js";
import type { LibrarySource, ManagedControllerDevice, PlatformConfiguration, Plugin } from "@polymer-fe/frontend";
import { platformName, useShell } from "../app/shell";
import { ACCENT, Button, Icon, Picker, Row, type IconName } from "../ui/controls";

const SOURCE_STATES: Record<LibrarySource["state"], string> = { watching: "Watching", scanning: "Scanning…", offline: "Offline", idle: "Waiting" };

function Library() {
  const shell = useShell();
  const sources = window.Polymer.library.sources;
  const [list, setList] = createSignal<readonly LibrarySource[]>([]);
  onMount(() => {
    void sources.list().then(setList, shell.fail);
    const changed = (event: Event) => setList((event as CustomEvent<readonly LibrarySource[]>).detail);
    sources.addEventListener("change", changed);
    onCleanup(() => sources.removeEventListener("change", changed));
  });
  const add = () => void showDirectoryPicker()
    .then(folder => sources.add(folder))
    .then(() => sources.list())
    .then(setList, error => { if (!(error instanceof DOMException && error.name === "AbortError")) shell.fail(error); });
  const remove = (source: LibrarySource) => void sources.remove(source.id).then(() => sources.list()).then(setList, shell.fail);
  const migrators = window.Polymer.plugin.list().filter(plugin => plugin.class === "migration");
  const [migrating, setMigrating] = createSignal<string | null>(null);
  const migrate = (plugin: Plugin) => void (migrating() === null && showDirectoryPicker()
    .then(folder => { setMigrating(plugin.id); return window.Polymer.library.migrate(plugin.id, folder); })
    .then(() => sources.list())
    .then(setList, error => { if (!(error instanceof DOMException && error.name === "AbortError")) shell.fail(error); })
    .finally(() => setMigrating(null)));
  return <>
    <Row icon="folder" label="Add a folder of games" caption="Polymer watches library folders for new games.">
      <Button tone="prominent" icon="plus" iconColor="#ffffff" label="Add Folder" onClick={add} />
    </Row>
    <For each={migrators}>{plugin => <Row icon="folder" label={`Import from ${plugin.name}`} caption={`Choose your ${plugin.name} folder. Favourites, ratings, categories and play history carry over.`}>
      <Button label={migrating() === plugin.id ? "Importing…" : "Choose Folder…"} onClick={() => migrate(plugin)} />
    </Row>}</For>
    <For each={list()}>{source => <Row icon="folder" caption={SOURCE_STATES[source.state]} label={source.root}>
      <Button icon="refresh" title="Scan" onClick={() => void sources.scan(source.id).catch(shell.fail)} />
      <Button icon="delete" title="Remove" onClick={() => remove(source)} />
    </Row>}</For>
  </>;
}

function Cores() {
  const shell = useShell();
  const [platforms, { mutate }] = createResource(() => window.Polymer.configuration.platforms.list());
  const choose = (platform: PlatformConfiguration, emulator: string) => void window.Polymer.configuration.platforms.update(platform.platform, { emulator: emulator || null })
    .then(updated => mutate(list => list?.map(item => item.platform === updated.platform ? updated : item)), shell.fail);
  return <Index each={platforms()}>{platform => <Picker label={platformName(platform().platform)} value={platform().settings.emulator ?? ""}
    options={[{ value: "", label: `Automatic (${platform().emulators[0] ?? "none"})` }, ...platform().emulators.map(id => ({ value: id, label: id }))]} onChange={value => choose(platform(), value)} />}</Index>;
}

function Controls() {
  const [devices, setDevices] = createSignal<readonly ManagedControllerDevice[]>(window.Polymer.controllers.devices);
  onMount(() => {
    const changed = () => setDevices([...window.Polymer.controllers.devices]);
    for (const event of ["statechange", "playerchange"]) window.Polymer.controllers.addEventListener(event, changed);
    onCleanup(() => { for (const event of ["statechange", "playerchange"]) window.Polymer.controllers.removeEventListener(event, changed); });
  });
  return <Show when={devices().length} fallback={<Row icon="gamepad" label="No controllers" caption="Connect a controller to see it here." />}>
    <For each={devices()}>{device => <Row icon="gamepad" caption={device.connected ? device.index === null ? "Connected" : `Player ${device.index + 1}` : "Not connected"} label={device.name}>
      <Show when={device.battery?.level !== null && device.battery}>{battery => <span class="gl-value">{battery().level}%</span>}</Show>
    </Row>}</For>
  </Show>;
}

function Appearance() {
  const shell = useShell();
  return <Row icon="palette" label="Polymer theme" caption="Reload Polymer in another theme.">
    <Button label="Switch Theme…" onClick={() => void window.Polymer.plugin.pickTheme().catch(shell.fail)} />
  </Row>;
}

function Plugins() {
  return <For each={window.Polymer.plugin.list()}>{plugin => <Row icon="extension" caption={`${plugin.class} plugin`} label={plugin.id}><span class="gl-value">{plugin.version}</span></Row>}</For>;
}

const TABS: { id: string; title: string; icon: IconName; content: () => JSX.Element }[] = [
  { id: "library", title: "Library", icon: "folder", content: () => <Library /> },
  { id: "cores", title: "Cores", icon: "extension", content: () => <Cores /> },
  { id: "controls", title: "Controls", icon: "gamepad", content: () => <Controls /> },
  { id: "appearance", title: "Appearance", icon: "palette", content: () => <Appearance /> },
  { id: "plugins", title: "Plugins", icon: "games", content: () => <Plugins /> },
];

const [tab, setTab] = createSignal(TABS[0].id);

export function SettingsPage() {
  const active = () => TABS.find(item => item.id === tab()) ?? TABS[0];
  return <section class="gl-subpage gl-settings">
    <div class="gl-tabs">
      <For each={TABS}>{item => <button type="button" class="gl-tab" aria-current={item.id === tab() ? "page" : undefined} data-autofocus={item.id === tab() || undefined}
        onClick={() => setTab(item.id)}><Icon name={item.icon} color={item.id === tab() ? ACCENT : undefined} /><span>{item.title}</span></button>}</For>
    </div>
    <div class="gl-settings-content">{active().content()}</div>
  </section>;
}

SettingsPage.step = (direction: number) => {
  const index = TABS.findIndex(item => item.id === tab());
  setTab(TABS[(index + direction + TABS.length) % TABS.length].id);
};
