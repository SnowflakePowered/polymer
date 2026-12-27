import { For, Show, createSignal } from "solid-js";
import { importSystemFiles, useControllerDevices, useLibrarySources, usePlatformConfigurations, useSystemFiles, useSystemKeyboard } from "@polymer-fe/solid/settings";
import type { ImportedKey, LibrarySource } from "@polymer-fe/frontend";
import { formatBytes } from "@polymer-fe/frontend/format";
import { emulatorName } from "@polymer-fe/frontend/emulators";
import { useShell } from "../../app/shell";
import { Button, ConfirmModal, ContextMenu, DropdownField, Field, Page, PagedSettings, ProgressBar, Throbber, ToggleField } from "../../ui";
import { platformName } from "../library/platform";
import { PluginsSection } from "./PluginsSection";
import "./settings.css";

function Platforms() {
  const shell = useShell();
  const { platforms, choose } = usePlatformConfigurations(shell.fail);
  return <Show when={!platforms.loading} fallback={<Throbber />}>
    <For each={platforms()}>{platform => <DropdownField label={platformName(platform.platform)} value={platform.settings.emulator ?? ""}
      options={[{ value: "", label: `Automatic (${platform.emulators[0] ? emulatorName(platform.emulators[0]) : "none"})` }, ...platform.emulators.map(id => ({ value: id, label: emulatorName(id) }))]} onChange={value => choose(platform, value)} />}</For>
  </Show>;
}

function Controllers() {
  const devices = useControllerDevices();
  const shell = useShell();
  return <><Field label="Controller order" onActivate={() => shell.update(state => { state.menu = "order"; })} />
  <Field label="Button mapping" onActivate={() => shell.navigate("/mapping")} />
  <h3 class="vp-section-title">Connected</h3>
  <Show when={devices().length} fallback={<Field label="No controllers" />}>
    <For each={devices()}>{device => <Field label={device.name} description={device.connected ? device.index === null ? "Connected" : `Player ${device.index + 1}` : "Not connected"}>
      <Show when={device.battery?.level !== null && device.battery}>{battery => <div class="vp-settings-battery"><ProgressBar value={(battery().level ?? 0) / 100} /></div>}</Show>
    </Field>}</For>
  </Show></>;
}

const SOURCE_STATES: Record<LibrarySource["state"], string> = {
  watching: "Watching for changes",
  scanning: "Scanning…",
  offline: "Not reachable. Its games stay in the library until it returns.",
  idle: "Waiting",
};

function Sources() {
  const shell = useShell();
  const { list, migrators, migrating, migrate, add, remove, scan } = useLibrarySources(shell.fail);
  const [removing, setRemoving] = createSignal<LibrarySource | null>(null);
  const [selected, setSelected] = createSignal<LibrarySource | null>(null);
  return <>
    <Field label="Add folder" onActivate={add} />
    <Show when={migrators.length}>
      <h3 class="vp-section-title">Import from another frontend</h3>
      <For each={migrators}>{plugin => <Field label={migrating() === plugin.id ? `${plugin.name} — Importing…` : plugin.name} disabled={migrating() !== null} onActivate={() => void migrate(plugin)} />}</For>
    </Show>
    <h3 class="vp-section-title">Library folders</h3>
    <Show when={list().length} fallback={<Field label="No folders" />}>
      <For each={list()}>{source => <Field label={source.root} description={SOURCE_STATES[source.state]} onActivate={() => setSelected(source)} />}</For>
    </Show>
    <ContextMenu open={!!selected()} title={selected()?.root} onClose={() => setSelected(null)} actions={[
      { label: "Rescan", disabled: selected()?.state !== "watching", run: () => { const source = selected(); if (source) void scan(source); } },
      { label: "Remove", danger: true, run: () => setRemoving(selected()) },
    ]} />
    <ConfirmModal open={!!removing()} title="Remove folder?" confirm="Remove" danger
      description={`Games added from ${removing()?.root ?? ""} will be removed from the library. Games you imported yourself are kept, and no files are deleted.`}
      onConfirm={() => { const source = removing(); setRemoving(null); if (source) remove(source); }} onClose={() => setRemoving(null)} />
  </>;
}

const VISIBLE_KEYS = 50;

function SystemFiles(props: { kind: "firmware" | "keys" }) {
  const shell = useShell();
  const { files, remove } = useSystemFiles(shell.fail);
  const [visible, setVisible] = createSignal(VISIBLE_KEYS);
  const entries = () => files()?.filter(entry => entry[props.kind].length) ?? [];
  const [removing, setRemoving] = createSignal<{ platform: string; key: ImportedKey } | null>(null);
  return <>
    <Field label={props.kind === "firmware" ? "Import firmware" : "Import keys"} onActivate={() => void importSystemFiles(shell.library, shell.fail)} />
    <Show when={files()} fallback={<Throbber />}>{list => <Show when={entries().length} fallback={<Field label="Nothing imported" />}>
      <For each={entries()}>{entry => <>
        <h3 class="vp-section-title">{platformName(entry.platform)}</h3>
        <Show when={props.kind === "firmware"}><For each={entry.firmware}>{file => <Field label={file.names[0] ?? file.label} description={formatBytes(file.byteLength)} focusable />}</For></Show>
        <Show when={props.kind === "keys"}><For each={entry.keys.slice(0, visible())}>{key => <Field label={key.id} description={[key.namespace === "content" ? "Content key" : "System key", key.titleId, formatBytes(key.byteLength)].filter(Boolean).join(" · ")}><Button danger onClick={() => setRemoving({ platform: entry.platform, key })}>Delete</Button></Field>}</For>
        <Show when={entry.keys.length > visible()}><Field label="Show more keys" onActivate={() => setVisible(count => count + VISIBLE_KEYS)} /></Show></Show>
      </>}</For>
    </Show>}</Show>
    <ConfirmModal open={!!removing()} title="Remove key?" confirm="Remove" danger
      description={`${removing()?.key.id ?? ""} will be removed. Games that need it will not start until it is imported again.`}
      onConfirm={() => { const item = removing(); setRemoving(null); if (item) remove(item.platform, item.key); }} onClose={() => setRemoving(null)} />
  </>;
}

function Appearance() {
  const shell = useShell();
  const keyboard = useSystemKeyboard(shell.fail);
  return <><ToggleField label="System keyboard" checked={keyboard.enabled()} onChange={keyboard.change} /><Field label="Switch theme" onActivate={() => void window.Polymer.plugin.pickTheme().catch(shell.fail)} /></>;
}

export function SettingsPage() {
  const shell = useShell();
  const [page, setPage] = createSignal("platforms");
  return <Page class="vp-settings" hints={[{ action: "activate", label: "Select" }, { action: "back", label: "Back" }]} onAction={action => {
    if (action.type !== "back") return false;
    shell.navigate("/");
    return true;
  }}>
    <PagedSettings title="Settings" active={page()} onChange={setPage} pages={[
      { id: "platforms", title: "Platforms", icon: "display", content: () => <Platforms /> },
      { id: "controllers", title: "Controllers", icon: "controller", content: () => <Controllers /> },
      { id: "sources", title: "Library folders", icon: "library", content: () => <Sources /> },
      { id: "firmware", title: "Firmware", icon: "storage", content: () => <SystemFiles kind="firmware" /> },
      { id: "keys", title: "Keys", icon: "key", content: () => <SystemFiles kind="keys" /> },
      { id: "themes", title: "Appearance", icon: "theme", content: () => <Appearance /> },
      { id: "about", title: "Plugins", icon: "info", separatorBefore: true, content: () => <PluginsSection /> },
    ]} />
  </Page>;
}
