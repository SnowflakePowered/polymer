import { For, Show, createSignal, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import { useControllerDevices, useLibrarySources, usePlatformConfigurations, useSystemKeyboard } from "@polymer-fe/solid/settings";
import type { LibrarySource, ManagedControllerDevice } from "@polymer-fe/frontend";
import { emulatorName } from "@polymer-fe/frontend/emulators";
import { platformName, useShell } from "../app/shell";
import { ActionButton, Arrow, Dialog, Icon, LinkRow, OptionStrip, Page, Row, type IconName } from "../ui/controls";
import { FONTS, Font } from "../app/font";
import { PageStack, Pages, type Detail, type DetailProps } from "../ui/stack";
import { ControllerOrderDialog } from "./ControllerOrderDialog";
import { KEYBOARD, SourcePage } from "./MappingSection";
import { SavesSection } from "./SavesSection";
import { StorageSection } from "./StorageSection";
import { PluginsSection } from "./PluginsSection";
import { AccountsSection } from "./AccountsSection";
import type { Arrangement } from "../home/layout";
import { useSearchParams } from "@solidjs/router";

const SOURCE_STATES: Record<LibrarySource["state"], string> = { watching: "Watching", scanning: "Scanning…", offline: "Offline", idle: "Waiting" };

function Library() {
  const shell = useShell();
  const { list, migrators, migrating, migrate, add, remove, scan } = useLibrarySources(shell.fail);
  const [removing, setRemoving] = createSignal<LibrarySource | null>(null);
  const [selected, setSelected] = createSignal<LibrarySource | null>(null);
  return <>
    <LinkRow icon="folder" label="Add folder" onClick={add} />
    <For each={migrators}>{plugin => <LinkRow icon="folder" label={migrating() === plugin.id ? "Importing…" : `Import from ${plugin.name}`} onClick={() => { if (migrating() === null) void migrate(plugin); }} />}</For>
    <For each={list()}>{source => <LinkRow icon="folder" caption={SOURCE_STATES[source.state]} label={source.root} onClick={() => setSelected(source)} />}</For>
    <Dialog open={!!selected()} title={selected()?.root ?? ""} onClose={() => setSelected(null)}>
      <LinkRow icon="folder" label="Rescan" onClick={() => { const source = selected(); setSelected(null); if (source) void scan(source); }} />
      <LinkRow icon="delete" label="Remove" onClick={() => { setRemoving(selected()); setSelected(null); }} />
    </Dialog>
    <Dialog open={!!removing()} title="Remove folder?" onClose={() => setRemoving(null)} buttons={<>
      <ActionButton tone="red" label="Cancel" focusable onClick={() => setRemoving(null)} />
      <ActionButton tone="green" label="Remove" focusable data-autofocus onClick={() => { const source = removing(); setRemoving(null); if (source) remove(source); }} />
    </>}><p>Games from {removing()?.root} leave the library. No files are deleted.</p></Dialog>
  </>;
}

function Platforms() {
  const shell = useShell();
  const { platforms, choose } = usePlatformConfigurations(shell.fail);
  return <For keyed={false} each={platforms()}>{platform => <OptionStrip label={platformName(platform().platform)} value={platform().settings.emulator ?? ""}
    options={[{ value: "", label: `Automatic (${platform().emulators[0] ? emulatorName(platform().emulators[0]) : "none"})` }, ...platform().emulators.map(id => ({ value: id, label: emulatorName(id) }))]} onChange={value => choose(platform(), value)} />}</For>;
}

function Controllers(props: DetailProps) {
  const devices = useControllerDevices();
  const [ordering, setOrdering] = createSignal(false);
  const link = (id: string, title: string) => ({ onClick: () => props.onOpen({ id, title, content: (open: DetailProps) => <SourcePage {...open} source={id} /> }) });
  const caption = (device: ManagedControllerDevice) => !device.connected ? "Not connected" : device.index === null ? "Connected" : `Player ${device.index + 1}`;
  const battery = (device: ManagedControllerDevice) => device.battery && device.battery.level !== null ? `${device.battery.level}%` : undefined;
  return <>
    <LinkRow icon="account" label="Controller order" onClick={() => setOrdering(true)} />
    <Show when={ordering()}><ControllerOrderDialog mappings={[]} onDone={() => setOrdering(false)} /></Show>
    <LinkRow icon="gamepad" label="Keyboard and mouse" {...link(KEYBOARD, "Keyboard and mouse")} />
    <For each={devices()} fallback={<Row icon="gamepad" label="Connect a controller to see it here." />}>{device =>
      <LinkRow icon="gamepad" caption={caption(device)} label={device.name} value={battery(device)} {...link(device.id, device.name)} />}</For>
  </>;
}

const ARRANGEMENTS: { value: Arrangement; label: string }[] = [
  { value: "title", label: "By title" },
  { value: "recent", label: "Recently played" },
  { value: "platform", label: "By platform" },
];

function HomeScreen() {
  const shell = useShell();
  const [choice, setChoice] = createSignal<(typeof ARRANGEMENTS)[number] | null>(null);
  const arrange = () => {
    shell.home.layout.arrange(choice()!.value, shell.state.games, path => shell.lastPlayed(path));
    setChoice(null);
    shell.home.go(0);
  };
  return <>
    <For each={ARRANGEMENTS}>{item => <LinkRow icon="library" label={item.label} onClick={() => setChoice(item)} />}</For>
    <Dialog open={!!choice()} title="Arrange the home screen?" onClose={() => setChoice(null)} buttons={<>
      <ActionButton tone="gray" label="Cancel" focusable onClick={() => setChoice(null)} />
      <ActionButton tone="cyan" label="Arrange" focusable data-autofocus onClick={arrange} />
    </>}><p>Your pages, folders and their backgrounds are replaced.</p></Dialog>
  </>;
}

function Appearance() {
  const shell = useShell();
  const keyboard = useSystemKeyboard(shell.fail);
  const importTheme = async () => {
    try {
      const [file] = await showOpenFilePicker({ types: [{ description: "Vita theme package", accept: { "application/octet-stream": [".pkg"] } }] });
      if (!file) return;
      const theme = await window.Polymer.plugin.packages.import("orbis", file);
      if (theme.resourceId) {
        await shell.themes.choose(theme.resourceId);
        shell.home.layout.resetWallpaperOverrides();
      }
    } catch (error) {
      if (!(error instanceof DOMException && error.name === "AbortError")) shell.fail(error);
    }
  };
  return <>
    <OptionStrip label="System keyboard" value={keyboard.enabled() ? "on" : "off"} options={[{ value: "on", label: "On" }, { value: "off", label: "Off" }]} onChange={value => void keyboard.change(value === "on")} />
    <OptionStrip label="Font" value={Font.current()} options={FONTS} onChange={Font.choose} />
    <LinkRow icon="palette" label="Import Vita theme" caption="Choose a PS Vita theme (.pkg)" onClick={() => void importTheme()} />
    <Show when={shell.themes.choices().length}>
      <OptionStrip label="Vita theme" value={shell.themes.current()?.value ?? ""} options={[{ value: "", label: "Default" }, ...shell.themes.choices()]} onChange={id => void shell.themes.choose(id).then(() => shell.home.layout.resetWallpaperOverrides()).catch(shell.fail)} />
    </Show>
    <LinkRow icon="palette" label="Switch theme" onClick={() => void window.Polymer.plugin.pickTheme().catch(shell.fail)} />
  </>;
}

const PLUGINS = "plugins";
const SECTIONS: { id: string; title: string; icon: IconName; content: (props: DetailProps) => JSX.Element }[] = [
  { id: "library", title: "Library", icon: "folder", content: () => <Library /> },
  { id: "platforms", title: "Platforms", icon: "library", content: () => <Platforms /> },
  { id: "controllers", title: "Controllers", icon: "gamepad", content: open => <Controllers {...open} /> },
  { id: "saves", title: "Saves", icon: "save", content: () => <SavesSection /> },
  { id: "storage", title: "Storage", icon: "storage", content: () => <StorageSection /> },
  { id: "accounts", title: "Accounts", icon: "account", content: () => <AccountsSection /> },
  { id: "home", title: "Home screen", icon: "library", content: () => <HomeScreen /> },
  { id: "appearance", title: "Appearance", icon: "palette", content: () => <Appearance /> },
  { id: PLUGINS, title: "Plugins", icon: "extension", content: open => <PluginsSection {...open} /> },
];

function Backdrop() {
  return <svg class="ob-settings-backdrop" viewBox="0 0 434 306" aria-hidden="true">
    <path d="M0 160V130Q0 80 50 80H132V52Q132 0 184 0H274Q326 0 326 52V80H434V160H366V148Q366 134 352 134H302Q288 134 288 148V160H170V148Q170 134 156 134H106Q92 134 92 148V160ZM170 80H288V60Q288 38 266 38H192Q170 38 170 60Z" fill="#ffffff" fill-opacity="0.07" fill-rule="evenodd" />
    <path d="M0 194H92V210Q92 224 106 224H156Q170 224 170 210V194H288V210Q288 224 302 224H352Q366 224 366 210V194H434V306H0Z" fill="#ffffff" fill-opacity="0.07" />
  </svg>;
}

export function SettingsPage() {
  const shell = useShell();
  const [query] = useSearchParams<{ section?: string }>();
  const sections: Detail = { id: "settings", title: "Settings", content: pages => <For each={SECTIONS}>{item =>
    <button type="button" class="ob-row ob-settings-entry" data-autofocus={item.id === query.section || undefined} onClick={() => pages.onOpen(item)}>
      <Icon name={item.icon} /><span class="ob-row-text">{item.title}</span><Arrow />
    </button>}</For> };
  const pages = new Pages(sections, ...untrack(() => SECTIONS.filter(item => item.id === query.section)));
  const back = () => { if (!pages.back()) shell.navigate("/", true); };
  return <Page class="ob-settings" onAction={action => {
    if (action.type === "back") back();
    return action.type === "back";
  }}>
    <Backdrop />
    <PageStack pages={pages} corner onBack={back} />
  </Page>;
}
