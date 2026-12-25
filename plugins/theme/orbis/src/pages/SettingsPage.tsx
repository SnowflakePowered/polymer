import { For, Index, Show, batch, createEffect, createSignal, on, onMount, type JSX } from "solid-js";
import { useControllerDevices, useLibrarySources, usePlatformConfigurations } from "@polymer-fe/solid/settings";
import type { LibrarySource, ManagedControllerDevice } from "@polymer-fe/frontend";
import { platformName, useShell } from "../app/shell";
import { ActionButton, CornerButton, Dialog, Icon, LinkRow, OptionStrip, Page, Row, type Detail, type DetailProps, type IconName } from "../ui/controls";
import { FONTS, Font } from "../app/font";
import { useNavigation } from "@polymer-fe/solid/navigation";
import { useSounds } from "../ui/sounds";
import { TouchScroll } from "../ui/scroll";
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
  return <>
    <Row icon="folder" caption="Library folder" label="Add a folder of games">
      <ActionButton tone="cyan" label="Browse" focusable onClick={add} />
    </Row>
    <For each={migrators}>{plugin => <Row icon="folder" caption="Import from another frontend" label={`Bring over your ${plugin.name} library`}>
      <ActionButton tone="cyan" label={migrating() === plugin.id ? "Importing…" : "Choose folder"} focusable onClick={() => migrate(plugin)} />
    </Row>}</For>
    <For each={list()}>{source => <Row icon="folder" caption={SOURCE_STATES[source.state]} label={source.root}>
      <ActionButton tone="cyan" label="Scan" focusable onClick={() => scan(source)} />
      <ActionButton tone="red" label="Remove" focusable onClick={() => setRemoving(source)} />
    </Row>}</For>
    <Dialog open={!!removing()} title="Remove folder?" onClose={() => setRemoving(null)} buttons={<>
      <ActionButton tone="red" label="Cancel" focusable onClick={() => setRemoving(null)} />
      <ActionButton tone="green" label="Remove" focusable data-autofocus onClick={() => { const source = removing(); setRemoving(null); if (source) remove(source); }} />
    </>}><p>Games from {removing()?.root} leave the library. No files are deleted.</p></Dialog>
  </>;
}

function Platforms() {
  const shell = useShell();
  const { platforms, choose } = usePlatformConfigurations(shell.fail);
  return <Index each={platforms()}>{platform => <OptionStrip label={platformName(platform().platform)} value={platform().settings.emulator ?? ""}
    options={[{ value: "", label: `Automatic (${platform().emulators[0] ?? "none"})` }, ...platform().emulators.map(id => ({ value: id, label: id }))]} onChange={value => choose(platform(), value)} />}</Index>;
}

function Controllers(props: DetailProps) {
  const devices = useControllerDevices();
  const [ordering, setOrdering] = createSignal(false);
  const link = (id: string, title: string) => ({ autofocus: id === props.last, onClick: () => props.onOpen({ id, title, content: (open: DetailProps) => <SourcePage {...open} source={id} /> }) });
  const caption = (device: ManagedControllerDevice) => !device.connected ? "Not connected" : device.index === null ? "Connected" : `Player ${device.index + 1}`;
  const battery = (device: ManagedControllerDevice) => device.battery && device.battery.level !== null ? `${device.battery.level}%` : undefined;
  return <>
    <LinkRow icon="account" caption="Controller order" label="Choose which player each controller is" onClick={() => setOrdering(true)} />
    <Show when={ordering()}><ControllerOrderDialog mappings={[]} onDone={() => setOrdering(false)} /></Show>
    <LinkRow icon="gamepad" label="Keyboard and mouse" {...link(KEYBOARD, "Keyboard and mouse")} />
    <For each={devices()} fallback={<Row icon="gamepad" label="Connect a controller to see it here." />}>{device =>
      <LinkRow icon="gamepad" caption={caption(device)} label={device.name} value={battery(device)} {...link(device.id, device.name)} />}</For>
  </>;
}

const ARRANGEMENTS: { value: Arrangement; label: string; detail: string }[] = [
  { value: "title", label: "By title", detail: "Every game in alphabetical order" },
  { value: "recent", label: "Recently played", detail: "The games you played last come first" },
  { value: "platform", label: "By platform", detail: "Each platform starts on a page of its own" },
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
    <For each={ARRANGEMENTS}>{item => <Row icon="library" caption={item.detail} label={item.label}>
      <ActionButton tone="cyan" label="Arrange" focusable onClick={() => setChoice(item)} />
    </Row>}</For>
    <Dialog open={!!choice()} title="Arrange the home screen?" onClose={() => setChoice(null)} buttons={<>
      <ActionButton tone="gray" label="Cancel" focusable onClick={() => setChoice(null)} />
      <ActionButton tone="cyan" label="Arrange" focusable data-autofocus onClick={arrange} />
    </>}><p>Your pages, folders and their backgrounds are replaced.</p></Dialog>
  </>;
}

function Appearance() {
  const shell = useShell();
  return <>
    <OptionStrip label="Font" value={Font.current()} options={FONTS} onChange={Font.choose} />
    <Row icon="palette" caption="Polymer theme" label="Reload Polymer in another theme">
      <ActionButton tone="cyan" label="Switch" focusable onClick={() => void window.Polymer.plugin.pickTheme().catch(shell.fail)} />
    </Row>
    <Row icon="extension" caption="Plugins" label="Install, update or remove plugins">
      <ActionButton tone="cyan" label="Manage" focusable onClick={() => void window.Polymer.plugin.manage().catch(shell.fail)} />
    </Row>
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
  const navigation = useNavigation();
  const sounds = useSounds();
  const [query] = useSearchParams<{ section?: string }>();
  const [section, setSection] = createSignal(query.section);
  const [last, setLast] = createSignal(query.section ?? SECTIONS[0].id);
  const active = () => SECTIONS.find(item => item.id === section());
  const [details, setDetails] = createSignal<readonly Detail[]>([]);
  const detail = () => details().at(-1);
  const [lastDetail, setLastDetail] = createSignal<string>();
  let list!: HTMLDivElement;
  onMount(() => {
    const scroll = new TouchScroll(list, shell.home.unit);
    createEffect(on([section, detail], () => scroll.halt()));
  });
  const open = (id: string) => { sounds.play("decide"); batch(() => { setLast(id); setLastDetail(undefined); setSection(id); }); };
  const openDetail = (detail: Detail) => { sounds.play("decide"); batch(() => { setLastDetail(undefined); setDetails(open => [...open, detail]); }); };
  const back = () => {
    if (!section()) return shell.navigate("/", true);
    if (detail()) batch(() => { setLastDetail(detail()!.id); setDetails(open => open.slice(0, -1)); });
    else setSection(undefined);
  };
  const pages: DetailProps = { get last() { return lastDetail(); }, onOpen: openDetail };
  return <Page class="ob-settings" focusWhen={() => [section(), detail()]} onAction={action => {
    if (action.type === "back") { back(); return true; }
    if (action.type !== "move" || list.contains(document.activeElement)) return false;
    navigation.items(list)[0]?.focus();
    return true;
  }}>
    <Backdrop />
    <h1 class="ob-settings-title">{detail()?.title ?? active()?.title ?? "Settings"}</h1>
    <div ref={list} class="ob-settings-view">
      <Show when={active()} keyed fallback={<nav class="ob-settings-list" aria-label="Settings">
        <For each={SECTIONS}>{item => <button type="button" class="ob-row ob-settings-entry" data-autofocus={item.id === last() || undefined} onClick={() => open(item.id)}>
          <Icon name={item.icon} /><span class="ob-row-text">{item.title}</span><Icon name="right" />
        </button>}</For>
      </nav>}>{item => <Show when={detail()} keyed fallback={<div class="ob-settings-list ob-settings-section">{item.content(pages)}</div>}>{current =>
        <div class="ob-settings-list ob-settings-section">{current.content(pages)}</div>}</Show>}</Show>
    </div>
    <CornerButton onClick={back} />
  </Page>;
}
