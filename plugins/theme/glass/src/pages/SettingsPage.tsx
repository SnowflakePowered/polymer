import { For, Index, Show, createEffect, createSignal, type JSX } from "solid-js";
import { importSystemFiles, useControllerDevices, useLibrarySources, usePlatformConfigurations, useSystemFiles } from "@polymer-fe/solid/settings";
import type { LibrarySource } from "@polymer-fe/frontend";
import { emulatorName } from "@polymer-fe/frontend/emulators";
import { platformName, useShell } from "../app/shell";
import { ACCENT, Button, Dropdown, Glass, Icon, Row, TrafficLights, dragArea, type IconName } from "../ui/controls";
import { ControlsPane } from "./controls/ControlsPane";
import { StoragePage } from "./StoragePage";
import { OrderSheet } from "./controls/OrderSheet";
import wood from "../assets/openemu/wood.webp";

const SOURCE_STATES: Record<LibrarySource["state"], string> = { watching: "Watching", scanning: "Scanning…", offline: "Offline", idle: "Waiting" };

function Library() {
  const shell = useShell();
  const { list, migrators, migrating, migrate, add, remove, scan } = useLibrarySources(shell.fail);
  return <>
    <Row icon="folder" label="Add a folder of games" caption="Polymer watches library folders for new games.">
      <Button tone="prominent" icon="plus" iconColor="#ffffff" label="Add Folder" onClick={add} />
    </Row>
    <For each={migrators}>{plugin => <Row icon="folder" label={`Import from ${plugin.name}`} caption={`Choose your ${plugin.name} folder. Favourites, ratings, categories and play history carry over.`}>
      <Button label={migrating() === plugin.id ? "Importing…" : "Choose Folder…"} onClick={() => migrate(plugin)} />
    </Row>}</For>
    <For each={list()}>{source => <Row icon="folder" caption={SOURCE_STATES[source.state]} label={source.root}>
      <Button icon="refresh" title="Scan" onClick={() => scan(source)} />
      <Button icon="delete" title="Remove" onClick={() => remove(source)} />
    </Row>}</For>
  </>;
}

const VISIBLE_KEYS = 50;

function SystemFiles() {
  const shell = useShell();
  const { files, remove } = useSystemFiles(shell.fail);
  return <>
    <Row icon="key" label="Import firmware and keys" caption="BIOS, firmware and key files are recognized and kept for the emulators that need them.">
      <Button tone="prominent" icon="plus" iconColor="#ffffff" label="Choose Files…" onClick={() => void importSystemFiles(shell.library, shell.fail)} />
    </Row>
    <For each={files()}>{entry => <>
      <For each={entry.firmware}>{file => <Row icon="storage" label={file.names[0] ?? file.label} caption={`${platformName(entry.platform)} firmware · ${file.byteLength.toLocaleString()} bytes`} />}</For>
      <For each={entry.keys.slice(0, VISIBLE_KEYS)}>{key => <Row icon="key" label={key.id} caption={[platformName(entry.platform), key.namespace === "content" ? "content key" : "system key", key.titleId].filter(Boolean).join(" · ")}>
        <Button icon="delete" title="Remove" onClick={() => remove(entry.platform, key)} />
      </Row>}</For>
      <Show when={entry.keys.length > VISIBLE_KEYS}><Row label={`${entry.keys.length - VISIBLE_KEYS} more ${platformName(entry.platform)} keys`} /></Show>
    </>}</For>
  </>;
}

function Cores() {
  const shell = useShell();
  const { platforms, choose } = usePlatformConfigurations(shell.fail);
  return <Index each={platforms()}>{platform => <Row label={platformName(platform().platform)}><Dropdown label={platformName(platform().platform)} value={platform().settings.emulator ?? ""}
    options={[{ value: "", label: `Automatic (${platform().emulators[0] ? emulatorName(platform().emulators[0]) : "none"})` }, ...platform().emulators.map(id => ({ value: id, label: emulatorName(id) }))]} onChange={value => choose(platform(), value)} /></Row>}</Index>;
}

function Controls() {
  const devices = useControllerDevices();
  const [ordering, setOrdering] = createSignal(false);
  return <><ControlsPane /><div class="gl-devices gl-surface"><Glass />
    <Row icon="gamepad" label="Player Order" caption="Connect controllers and choose which player each one is."><Button label="Change Order…" onClick={() => setOrdering(true)} /></Row>
    <Show when={ordering()}><OrderSheet mappings={[]} onDone={() => setOrdering(false)} /></Show>
    <Show when={devices().length} fallback={<Row icon="gamepad" label="No controllers" caption="Connect a controller to see it here." />}>
    <For each={devices()}>{device => <Row icon="gamepad" caption={device.connected ? device.index === null ? "Connected" : `Player ${device.index + 1}` : "Not connected"} label={device.name}>
      <Show when={device.battery?.level !== null && device.battery}>{battery => <span class="gl-value">{battery().level}%</span>}</Show>
    </Row>}</For>
  </Show></div></>;
}

function Appearance() {
  const shell = useShell();
  return <Row icon="palette" label="Polymer theme" caption="Reload Polymer in another theme.">
    <Button label="Switch Theme…" onClick={() => void window.Polymer.plugin.pickTheme(shell.settingsWindow()).catch(shell.fail)} />
  </Row>;
}

function Plugins() {
  const shell = useShell();
  return <>
    <Row icon="extension" label="Manage plugins" caption="Install, update or remove plugins.">
      <Button label="Manage…" onClick={() => void window.Polymer.plugin.manage(shell.settingsWindow()).catch(shell.fail)} />
    </Row>
    <For each={window.Polymer.plugin.list()}>{plugin => <Row icon="extension" caption={`${plugin.class} plugin`} label={plugin.name}><span class="gl-value">{plugin.version}</span></Row>}</For>
  </>;
}

const TABS: { id: string; title: string; icon: IconName; content: () => JSX.Element }[] = [
  { id: "library", title: "Library", icon: "folder", content: () => <Library /> },
  { id: "cores", title: "Cores", icon: "extension", content: () => <Cores /> },
  { id: "firmware", title: "Firmware", icon: "key", content: () => <SystemFiles /> },
  { id: "storage", title: "Storage", icon: "storage", content: () => <StoragePage /> },
  { id: "controls", title: "Controls", icon: "gamepad", content: () => <Controls /> },
  { id: "appearance", title: "Appearance", icon: "palette", content: () => <Appearance /> },
  { id: "plugins", title: "Plugins", icon: "games", content: () => <Plugins /> },
];

const [tab, setTab] = createSignal(TABS[0].id);

export function SettingsPage() {
  const shell = useShell();
  createEffect(() => { if (shell.state.storage) setTab("storage"); });
  const active = () => TABS.find(item => item.id === tab()) ?? TABS[0];
  const wooden = () => tab() === "controls";
  return <section class="gl-subpage gl-settings" data-wood={wooden() || undefined}>
    <Show when={wooden()}><img class="gl-wood" src={wood} alt="" /></Show>
    <div class="gl-tabs">
      <For each={TABS}>{item => <button type="button" class="gl-tab" aria-current={item.id === tab() ? "page" : undefined} data-autofocus={item.id === tab() || undefined}
        onClick={() => setTab(item.id)}><Icon name={item.icon} color={item.id === tab() ? ACCENT : undefined} /><span>{item.title}</span></button>}</For>
    </div>
    <div class="gl-settings-content">{active().content()}</div>
  </section>;
}

export function SettingsWindow(props: { window: Window }) {
  const active = () => TABS.find(item => item.id === tab()) ?? TABS[0];
  const wooden = () => tab() === "controls";
  return <div class="gl-prefs" data-wood={wooden() || undefined}>
    <header class="gl-prefs-bar" {...dragArea(() => props.window)}>
      <TrafficLights window={props.window} />
      <h1 class="gl-prefs-title">{active().title}</h1>
      <nav class="gl-prefs-tabs" aria-label="Settings">
        <For each={TABS}>{item => <button type="button" class="gl-prefs-tab" aria-current={item.id === tab() ? "page" : undefined} data-autofocus={item.id === tab() || undefined}
          onClick={() => setTab(item.id)}><Icon name={item.icon} color={item.id === tab() ? ACCENT : undefined} /><span>{item.title}</span></button>}</For>
      </nav>
    </header>
    <div class="gl-prefs-body">
      <div class="gl-prefs-content">
        <Show when={wooden()}><img class="gl-wood" src={wood} alt="" /></Show>
        {active().content()}
      </div>
    </div>
  </div>;
}

SettingsPage.step = (direction: number) => {
  const index = TABS.findIndex(item => item.id === tab());
  setTab(TABS[(index + direction + TABS.length) % TABS.length].id);
};
