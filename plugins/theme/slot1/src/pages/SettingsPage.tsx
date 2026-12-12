import { For, Index, Show, createResource, createSignal, onCleanup, onMount, type JSX } from "solid-js";
import type { LibrarySource, ManagedControllerDevice, PlatformConfiguration, Plugin } from "@polymer-fe/frontend";
import { platformName, useShell } from "../app/shell";
import { ActionButton, Dialog, Icon, OptionStrip, Page, Row, type IconName } from "../ui/controls";
import { useInputScope, useNavigation } from "@polymer-fe/solid/navigation";
import { ControllerOrderDialog } from "./ControllerOrderDialog";
import { MappingSection } from "./MappingSection";
import { SavesSection } from "./SavesSection";

const SOURCE_STATES: Record<LibrarySource["state"], string> = { watching: "Watching", scanning: "Scanning…", offline: "Offline", idle: "Waiting" };

function Library() {
  const shell = useShell();
  const sources = window.Polymer.library.sources;
  const [list, setList] = createSignal<readonly LibrarySource[]>([]);
  const [removing, setRemoving] = createSignal<LibrarySource | null>(null);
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
    <Row icon="folder" caption="Library folder" label="Add a folder of games">
      <ActionButton tone="cyan" label="Browse" focusable onClick={add} />
    </Row>
    <For each={migrators}>{plugin => <Row icon="folder" caption="Import from another frontend" label={`Bring over your ${plugin.name} library`}>
      <ActionButton tone="cyan" label={migrating() === plugin.id ? "Importing…" : "Choose folder"} focusable onClick={() => migrate(plugin)} />
    </Row>}</For>
    <For each={list()}>{source => <Row icon="folder" caption={SOURCE_STATES[source.state]} label={source.root}>
      <ActionButton tone="cyan" icon="refresh" label="Scan" focusable onClick={() => void sources.scan(source.id).catch(shell.fail)} />
      <ActionButton tone="red" icon="delete" label="Remove" focusable onClick={() => setRemoving(source)} />
    </Row>}</For>
    <Dialog open={!!removing()} title="Remove folder?" onClose={() => setRemoving(null)} buttons={<>
      <ActionButton tone="red" label="Cancel" focusable onClick={() => setRemoving(null)} />
      <ActionButton tone="green" label="Remove" focusable data-autofocus onClick={() => { const source = removing(); setRemoving(null); if (source) remove(source); }} />
    </>}><p>Games from {removing()?.root} leave the library. No files are deleted.</p></Dialog>
  </>;
}

function Platforms() {
  const shell = useShell();
  const [platforms, { mutate }] = createResource(() => window.Polymer.configuration.platforms.list());
  const choose = (platform: PlatformConfiguration, emulator: string) => void window.Polymer.configuration.platforms.update(platform.platform, { emulator: emulator || null })
    .then(updated => mutate(list => list?.map(item => item.platform === updated.platform ? updated : item)), shell.fail);
  return <Index each={platforms()}>{platform => <OptionStrip label={platformName(platform().platform)} value={platform().settings.emulator ?? ""}
    options={[{ value: "", label: `Automatic (${platform().emulators[0] ?? "none"})` }, ...platform().emulators.map(id => ({ value: id, label: id }))]} onChange={value => choose(platform(), value)} />}</Index>;
}

function Controllers() {
  const [devices, setDevices] = createSignal<readonly ManagedControllerDevice[]>(window.Polymer.controllers.devices);
  onMount(() => {
    const changed = () => setDevices([...window.Polymer.controllers.devices]);
    for (const event of ["statechange", "playerchange"]) window.Polymer.controllers.addEventListener(event, changed);
    onCleanup(() => { for (const event of ["statechange", "playerchange"]) window.Polymer.controllers.removeEventListener(event, changed); });
  });
  const [ordering, setOrdering] = createSignal(false);
  return <>
    <Row icon="gamepad" caption="Controller order" label="Choose which player each controller is">
      <ActionButton tone="cyan" label="Change" focusable onClick={() => setOrdering(true)} />
    </Row>
    <Show when={ordering()}><ControllerOrderDialog mappings={[]} onDone={() => setOrdering(false)} /></Show>
    <Show when={devices().length} fallback={<Row icon="gamepad" label="Connect a controller to see it here." />}>
      <For each={devices()}>{device => <Row icon="gamepad" caption={device.connected ? device.index === null ? "Connected" : `Player ${device.index + 1}` : "Not connected"} label={device.name}>
        <Show when={device.battery?.level !== null && device.battery}>{battery => <span>{battery().level}%</span>}</Show>
      </Row>}</For>
    </Show>
    <MappingSection />
  </>;
}

function Appearance() {
  const shell = useShell();
  return <Row icon="palette" caption="Polymer theme" label="Reload Polymer in another theme">
    <ActionButton tone="cyan" label="Switch" focusable onClick={() => void window.Polymer.plugin.pickTheme().catch(shell.fail)} />
  </Row>;
}

function About() {
  return <For each={window.Polymer.plugin.list()}>{plugin => <Row icon="extension" caption={`${plugin.class} plugin`} label={plugin.id}><span>{plugin.version}</span></Row>}</For>;
}

const SECTIONS: { id: string; title: string; icon: IconName; content: () => JSX.Element }[] = [
  { id: "library", title: "Library", icon: "folder", content: () => <Library /> },
  { id: "platforms", title: "Platforms", icon: "library", content: () => <Platforms /> },
  { id: "controllers", title: "Controllers", icon: "gamepad", content: () => <Controllers /> },
  { id: "saves", title: "Saves", icon: "save", content: () => <SavesSection /> },
  { id: "appearance", title: "Appearance", icon: "palette", content: () => <Appearance /> },
  { id: "about", title: "Plugins", icon: "extension", content: () => <About /> },
];

export function SettingsPage() {
  const shell = useShell();
  const navigation = useNavigation();
  const [section, setSection] = createSignal(SECTIONS[0].id);
  const active = () => SECTIONS.find(item => item.id === section()) ?? SECTIONS[0];
  let chips!: HTMLElement, content!: HTMLDivElement;
  useInputScope(() => ({ root: chips, navigation: true, handle: action => {
    if (action.type !== "move" || action.direction !== "right") return false;
    navigation.items(content)[0]?.focus();
    return true;
  } }));
  useInputScope(() => ({ root: content, navigation: true, handle: action => {
    const back = action.type === "back";
    if (!back && (action.type !== "move" || action.direction !== "left")) return false;
    if (back || !navigation.move(content, "left")) chips.querySelector<HTMLElement>("[aria-current='page']")?.focus();
    return true;
  } }));
  return <Page onAction={action => {
    if (action.type !== "back") return false;
    shell.navigate("/", true);
    return true;
  }}>
    <section class="sk-panel sk-sheet sk-settings">
      <div class="sk-chips">
        <nav ref={chips} class="sk-panel-scroll" aria-label="Settings">
          <Index each={SECTIONS}>{item => <button type="button" class="sk-chip" aria-current={item().id === section() ? "page" : undefined} data-autofocus={item().id === section() || undefined}
            onFocus={() => setSection(item().id)} onClick={() => setSection(item().id)}><Icon name={item().icon} /><span>{item().title}</span></button>}</Index>
        </nav>
        <ActionButton action="back" tone="red" label="Close" onClick={() => shell.navigate("/", true)} />
      </div>
      <div ref={content} class="sk-panel-scroll sk-settings-content">{active().content()}</div>
    </section>
  </Page>;
}
