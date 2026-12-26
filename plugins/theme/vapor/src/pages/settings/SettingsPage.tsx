import { For, Match, Show, Switch, createResource, createSignal } from "solid-js";
import { importSystemFiles, useControllerDevices, useLibrarySources, usePlatformConfigurations, useSystemFiles } from "@polymer-fe/solid/settings";
import type { ImportedKey, LibrarySource, Plugin, PluginOption } from "@polymer-fe/frontend";
import { emulatorName } from "@polymer-fe/frontend/emulators";
import { useShell } from "../../app/shell";
import { Button, ConfirmModal, DropdownField, Field, Page, PagedSettings, ProgressBar, Throbber, ToggleField } from "../../ui";
import { platformName } from "../library/platform";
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
  return <><Field label="Controller order" description="Connect controllers and choose which player each one is."><Button onClick={() => shell.update("menu", "order")}>Change order</Button></Field>
  <Field label="Button mapping" description="Rebind buttons, sticks and keys for each controller."><Button onClick={() => shell.navigate("/mapping")}>Edit mapping</Button></Field>
  <h3 class="vp-section-title">Connected</h3>
  <Show when={devices().length} fallback={<Field label="No controllers" description="Connect a controller to see it here." />}>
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
  return <>
    <Field label="Add folder" description="Games in library folders are added automatically and kept up to date as files are added or removed. Installed PC games and installable packages are skipped.">
      <Button primary onClick={add}>Browse…</Button>
    </Field>
    <Show when={migrators.length}>
      <h3 class="vp-section-title">Import from another frontend</h3>
      <For each={migrators}>{plugin => <Field label={plugin.name} description={`Choose your ${plugin.name} folder. Its game folders are added, its games are imported, and favourites, ratings, categories and play history carry over.`}>
        <Button disabled={migrating() !== null} onClick={() => migrate(plugin)}>{migrating() === plugin.id ? "Importing…" : "Choose folder…"}</Button>
      </Field>}</For>
    </Show>
    <h3 class="vp-section-title">Library folders</h3>
    <Show when={list().length} fallback={<Field label="No folders" description="Add a folder to keep its games in your library." />}>
      <For each={list()}>{source => <Field label={source.root} description={SOURCE_STATES[source.state]}>
        <Button disabled={source.state !== "watching"} onClick={() => scan(source)}>Rescan</Button>
        <Button danger onClick={() => setRemoving(source)}>Remove</Button>
      </Field>}</For>
    </Show>
    <ConfirmModal open={!!removing()} title="Remove folder?" confirm="Remove" danger
      description={`Games added from ${removing()?.root ?? ""} will be removed from the library. Games you imported yourself are kept, and no files are deleted.`}
      onConfirm={() => { const source = removing(); setRemoving(null); if (source) remove(source); }} onClose={() => setRemoving(null)} />
  </>;
}

const VISIBLE_KEYS = 50;

function SystemFiles() {
  const shell = useShell();
  const { files, remove } = useSystemFiles(shell.fail);
  const [removing, setRemoving] = createSignal<{ platform: string; key: ImportedKey } | null>(null);
  return <>
    <Field label="Import firmware and keys" description="BIOS, firmware and key files are recognized and kept for the emulators that need them.">
      <Button primary onClick={() => void importSystemFiles(shell.library, shell.fail)}>Browse…</Button>
    </Field>
    <Show when={files()} fallback={<Throbber />}>{list => <Show when={list().length} fallback={<Field label="Nothing imported" description="Imported BIOS, firmware and keys appear here." />}>
      <For each={list()}>{entry => <>
        <h3 class="vp-section-title">{platformName(entry.platform)}</h3>
        <For each={entry.firmware}>{file => <Field label={file.names[0] ?? file.label} description={`Firmware · ${file.label} · ${file.byteLength.toLocaleString()} bytes`} />}</For>
        <For each={entry.keys.slice(0, VISIBLE_KEYS)}>{key => <Field label={key.id} description={[key.namespace === "content" ? "Content key" : "System key", key.titleId].filter(Boolean).join(" · ")}>
          <Button danger onClick={() => setRemoving({ platform: entry.platform, key })}>Remove</Button>
        </Field>}</For>
        <Show when={entry.keys.length > VISIBLE_KEYS}><Field label={`${entry.keys.length - VISIBLE_KEYS} more keys`} /></Show>
      </>}</For>
    </Show>}</Show>
    <ConfirmModal open={!!removing()} title="Remove key?" confirm="Remove" danger
      description={`${removing()?.key.id ?? ""} will be removed. Games that need it will not start until it is imported again.`}
      onConfirm={() => { const item = removing(); setRemoving(null); if (item) remove(item.platform, item.key); }} onClose={() => setRemoving(null)} />
  </>;
}

function PluginSettings() {
  const shell = useShell();
  const [plugins, { refetch }] = createResource(() => Promise.all(window.Polymer.plugin.list().map(async plugin => ({ plugin, options: await plugin.config() }))));
  const configure = (plugin: Plugin, option: PluginOption, value: unknown) => void plugin.configure(option.key, value)
    .then(() => refetch(), shell.fail);
  return <Show when={plugins()} fallback={<Throbber />}><For each={plugins()}>{({ plugin, options }) => <>
    <h3 class="vp-section-title">{plugin.id}</h3>
    <Field label="Version" description={`${plugin.class} plugin`}><span class="vp-settings-version">{plugin.version}</span></Field>
    <For each={options}>{option => <Switch fallback={<Field label={option.display} description={String(option.value)} />}>
      <Match when={option.choices.length}>
        <DropdownField label={option.display} value={String(option.value)} options={option.choices.map(choice => ({ value: String(choice.value), label: choice.label }))}
          onChange={value => configure(plugin, option, option.choices.find(choice => String(choice.value) === value)?.value)} />
      </Match>
      <Match when={typeof option.default === "boolean"}>
        <ToggleField label={option.display} checked={option.value === true} onChange={checked => configure(plugin, option, checked)} />
      </Match>
    </Switch>}</For>
  </>}</For></Show>;
}

function Themes() {
  const shell = useShell();
  return <Field label="Polymer theme" description="Reload Polymer in another theme.">
    <Button onClick={() => void window.Polymer.plugin.pickTheme().catch(shell.fail)}>Switch theme</Button>
  </Field>;
}

function Plugins() {
  const shell = useShell();
  return <>
    <Field label="Plugins" description="Install, update or remove plugins.">
      <Button onClick={() => void window.Polymer.plugin.manage().catch(shell.fail)}>Manage plugins</Button>
    </Field>
    <PluginSettings />
  </>;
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
      { id: "firmware", title: "Firmware and keys", icon: "key", content: () => <SystemFiles /> },
      { id: "themes", title: "Themes", icon: "theme", content: () => <Themes /> },
      { id: "about", title: "Plugins", icon: "info", separatorBefore: true, content: () => <Plugins /> },
    ]} />
  </Page>;
}
