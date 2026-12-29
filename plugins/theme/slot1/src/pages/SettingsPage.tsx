import { For, Show, createSignal } from "solid-js";
import type { JSX } from "@solidjs/web";
import { formatBytes } from "@polymer-fe/frontend/format";
import { importSystemFiles, useControllerDevices, useLibrarySources, usePlatformConfigurations, useSystemFiles, useSystemKeyboard } from "@polymer-fe/solid/settings";
import type { ImportedKey, LibrarySource } from "@polymer-fe/frontend";
import { emulatorName } from "@polymer-fe/frontend/emulators";
import { FONTS, platformName, useShell, type FontName } from "../app/shell";
import { PALETTES, PATTERNS, type GradientSource, type PaletteName } from "../ui/appearance";
import { ActionButton, Dialog, Icon, OptionStrip, Page, Row, Slider, type IconName } from "../ui/controls";
import { useInputScope, useNavigation } from "@polymer-fe/solid/navigation";
import { ControllerOrderDialog } from "./ControllerOrderDialog";
import { MappingSection } from "./MappingSection";
import { SavesSection } from "./SavesSection";
import { CartStage } from "../ui/cart";
import { StorageSection } from "./StorageSection";
import { PluginSettingsSection } from "./PluginSettingsSection";
import { AccountsSection } from "./AccountsSection";
import { useSearchParams } from "@solidjs/router";

const SOURCE_STATES: Record<LibrarySource["state"], string> = { watching: "Watching", scanning: "Scanning…", offline: "Offline", idle: "Waiting" };

function Library() {
  const shell = useShell();
  const { list, migrators, migrating, migrate, add, remove, scan } = useLibrarySources(shell.fail);
  const [removing, setRemoving] = createSignal<LibrarySource | null>(null);
  const [selected, setSelected] = createSignal<LibrarySource | null>(null);
  const [picking, setPicking] = createSignal(false);
  const addGame = async () => {
    if (picking()) return;
    setPicking(true);
    try {
      const [file] = await showOpenFilePicker();
      if (file) await shell.library.import(file);
    } catch (error) {
      if (!(error instanceof DOMException && error.name === "AbortError")) shell.fail(error);
    } finally {
      setPicking(false);
    }
  };
  return <>
    <Row icon="folder" label="Add folder" onActivate={add} />
    <Row icon="gamepad" label="Add game" disabled={picking()} onActivate={() => void addGame()} />
    <For each={migrators}>{plugin => <Row icon="folder" label={migrating() === plugin.id ? "Importing…" : `Import from ${plugin.name}`} disabled={migrating() !== null} onActivate={() => void migrate(plugin)} />}</For>
    <For each={list()}>{source => <Row icon="folder" caption={SOURCE_STATES[source.state]} label={source.root} onActivate={() => setSelected(source)} />}</For>
    <Show when={shell.state.hidden.length}>
      <h2 class="sk-heading">Hidden games</h2>
      <For each={shell.state.hidden}>{item => <Row icon="eye" caption="Unhide" label={CartStage.look(item.paths[0])?.name || item.name}
        onActivate={() => void shell.setFlag(item.id, "user.hidden", false).catch(shell.fail)} />}</For>
    </Show>
    <Dialog open={!!selected()} title={selected()?.root ?? ""} onClose={() => setSelected(null)}>
      <Row icon="folder" label="Rescan" onActivate={() => { const source = selected(); setSelected(null); if (source) void scan(source); }} />
      <Row icon="delete" label="Remove" onActivate={() => { setRemoving(selected()); setSelected(null); }} />
    </Dialog>
    <Dialog open={!!removing()} title="Remove folder?" onClose={() => setRemoving(null)} buttons={<>
      <ActionButton tone="red" label="Cancel" focusable onClick={() => setRemoving(null)} />
      <ActionButton tone="green" label="Remove" focusable data-autofocus onClick={() => { const source = removing(); setRemoving(null); if (source) remove(source); }} />
    </>}><p>Games from {removing()?.root} leave the library. No files are deleted.</p></Dialog>
  </>;
}

const VISIBLE_KEYS = 50;

function SystemFiles() {
  const shell = useShell();
  const { files, remove } = useSystemFiles(shell.fail);
  const [removing, setRemoving] = createSignal<{ platform: string; key: ImportedKey } | null>(null);
  return <>
    <Row icon="key" label="Import firmware and keys" onActivate={() => void importSystemFiles(shell.library, shell.fail)} />
    <For each={files()}>{entry => <>
      <h2 class="sk-heading">{platformName(entry.platform)}</h2>
      <For each={entry.firmware}>{file => <Row icon="storage" caption={`Firmware · ${formatBytes(file.byteLength)}`} label={file.names[0] ?? file.label} />}</For>
      <For each={entry.keys.slice(0, VISIBLE_KEYS)}>{key => <Row icon="key" caption={[key.namespace === "content" ? "Content key" : "System key", key.titleId].filter(Boolean).join(" · ")} label={key.id}><ActionButton tone="red" icon="delete" label="Delete" focusable onClick={() => setRemoving({ platform: entry.platform, key })} /></Row>}</For>
      <Show when={entry.keys.length > VISIBLE_KEYS}><Row icon="key" label={`${entry.keys.length - VISIBLE_KEYS} more keys`} /></Show>
    </>}</For>
    <Show when={files() && !files()!.length}><Row icon="key" label="Nothing imported" /></Show>
    <Dialog open={!!removing()} title="Remove key?" onClose={() => setRemoving(null)} buttons={<>
      <ActionButton tone="red" label="Cancel" focusable onClick={() => setRemoving(null)} />
      <ActionButton tone="green" label="Remove" focusable data-autofocus onClick={() => { const item = removing(); setRemoving(null); if (item) remove(item.platform, item.key); }} />
    </>}><p>{removing()?.key.id} will be removed. Games that need it will not start until it is imported again.</p></Dialog>
  </>;
}

function Platforms() {
  const shell = useShell();
  const { platforms, choose } = usePlatformConfigurations(shell.fail);
  return <For keyed={false} each={platforms()}>{platform => <OptionStrip label={platformName(platform().platform)} value={platform().settings.emulator ?? ""}
    options={[{ value: "", label: `Automatic (${platform().emulators[0] ? emulatorName(platform().emulators[0]) : "none"})` }, ...platform().emulators.map(id => ({ value: id, label: emulatorName(id) }))]} onChange={value => choose(platform(), value)} />}</For>;
}

function Controllers() {
  const devices = useControllerDevices();
  const [ordering, setOrdering] = createSignal(false);
  return <>
    <Row icon="gamepad" label="Controller order" onActivate={() => setOrdering(true)} />
    <Show when={ordering()}><ControllerOrderDialog mappings={[]} onDone={() => setOrdering(false)} /></Show>
    <Show when={devices().length} fallback={<Row icon="gamepad" label="Connect a controller to see it here." />}>
      <For each={devices()}>{device => <Row icon="gamepad" caption={device.connected ? device.index === null ? "Connected" : `Player ${device.index + 1}` : "Not connected"} label={device.name}>
        <Show when={device.battery?.level !== null && device.battery}>{battery => <span>{battery().level}%</span>}</Show>
      </Row>}</For>
    </Show>
    <MappingSection />
  </>;
}

const GRADIENTS: { value: GradientSource; label: string }[] = [{ value: "palette", label: "Match palette" }, { value: "platform", label: "Match platform style" }, { value: "art", label: "Auto (from game art)" }];
const TOGGLE = [{ value: "off", label: "Off" }, { value: "on", label: "On" }] as const;
const SWITCH = (on: boolean) => on ? "on" : "off";

function Appearance() {
  const shell = useShell();
  const keyboard = useSystemKeyboard(shell.fail);
  return <>
    <OptionStrip label="System keyboard" value={SWITCH(keyboard.enabled())} options={TOGGLE} onChange={value => void keyboard.change(value === "on")} />
    <OptionStrip label="Mode" value={shell.state.mode} options={[{ value: "light", label: "Light" }, { value: "dark", label: "Dark" }]} onChange={mode => shell.setMode(mode)} />
    <OptionStrip label="Font" value={shell.state.font} options={(Object.keys(FONTS) as FontName[]).map(font => ({ value: font, label: font }))} onChange={font => shell.setFont(font)} />
    <OptionStrip label="Palette" value={shell.state.appearance.palette} options={(Object.keys(PALETTES) as PaletteName[]).map(palette => ({ value: palette, label: palette }))} onChange={palette => shell.setAppearance("palette", palette)} />
    <OptionStrip label="Background pattern" value={shell.state.appearance.pattern} options={PATTERNS.map(pattern => ({ value: pattern, label: pattern }))} onChange={pattern => shell.setAppearance("pattern", pattern)} />
    <OptionStrip<GradientSource> label="Background gradient" value={shell.state.appearance.gradient} options={GRADIENTS} onChange={gradient => shell.setAppearance("gradient", gradient)} />
    <OptionStrip label="Flip background gradient" value={SWITCH(shell.state.appearance.flip)} options={TOGGLE} onChange={value => shell.setAppearance("flip", value === "on")} />
    <Slider label="Background pattern scale" value={shell.state.appearance.scale} min={0.5} max={3} step={0.05} onChange={value => shell.setAppearance("scale", value)} />
    <Slider label="Background scroll speed" value={shell.state.appearance.speed} min={0} max={5} step={0.05} onChange={value => shell.setAppearance("speed", value)} />
    <OptionStrip label="Display battery percentage" value={SWITCH(shell.state.appearance.battery)} options={TOGGLE} onChange={value => shell.setAppearance("battery", value === "on")} />
    <OptionStrip label="Fill carousel with duplicates" value={SWITCH(shell.state.appearance.duplicateFill)} options={TOGGLE} onChange={value => shell.setAppearance("duplicateFill", value === "on")} />
    <OptionStrip label="Use 24-hour format" value={SWITCH(shell.state.appearance.hours24)} options={TOGGLE} onChange={value => shell.setAppearance("hours24", value === "on")} />
    <OptionStrip label="Display seconds" value={SWITCH(shell.state.appearance.seconds)} options={TOGGLE} onChange={value => shell.setAppearance("seconds", value === "on")} />
    <Row icon="palette" label="Switch theme" onActivate={() => void window.Polymer.plugin.pickTheme().catch(shell.fail)} />
  </>;
}

function Plugins() {
  const shell = useShell();
  return <>
    <Row icon="extension" label="Manage plugins" onActivate={() => void window.Polymer.plugin.manage().catch(shell.fail)} />
    <For each={window.Polymer.plugin.list()}>{plugin => <Row icon="extension" caption={`${plugin.class} plugin`} label={plugin.name}><span>{plugin.version}</span></Row>}</For>
  </>;
}

const SECTIONS: { id: string; title: string; icon: IconName; content: () => JSX.Element }[] = [
  { id: "library", title: "Library", icon: "folder", content: () => <Library /> },
  { id: "platforms", title: "Platforms", icon: "library", content: () => <Platforms /> },
  { id: "firmware", title: "Firmware", icon: "key", content: () => <SystemFiles /> },
  { id: "controllers", title: "Controllers", icon: "gamepad", content: () => <Controllers /> },
  { id: "saves", title: "Saves", icon: "save", content: () => <SavesSection /> },
  { id: "storage", title: "Storage", icon: "storage", content: () => <StorageSection /> },
  { id: "accounts", title: "Accounts", icon: "account", content: () => <AccountsSection /> },
  { id: "appearance", title: "Appearance", icon: "palette", content: () => <Appearance /> },
  { id: "plugin-settings", title: "Options", icon: "settings", content: () => <PluginSettingsSection /> },
  { id: "about", title: "Plugins", icon: "extension", content: () => <Plugins /> },
];

const HOLD = {
  repeatDelay: (count: number) => count === 0 ? 300 : count < 10 ? 80 : 40,
  dominantAxisThreshold: 79 * 256,
};

export function SettingsPage() {
  const shell = useShell();
  const navigation = useNavigation();
  const [query] = useSearchParams<{ section?: string }>();
  const [section, setSection] = createSignal(query.section ?? SECTIONS[0].id);
  const active = () => SECTIONS.find(item => item.id === section()) ?? SECTIONS[0];
  let chips!: HTMLElement, content!: HTMLDivElement;
  useInputScope(() => ({ root: chips, navigation: true, controller: { ...HOLD, repeatRoot: () => chips }, handle: action => {
    if (action.type !== "move" || action.direction !== "right") return false;
    navigation.items(content)[0]?.focus();
    return true;
  } }));
  useInputScope(() => ({ root: content, navigation: true, controller: { ...HOLD, repeatRoot: () => content }, handle: action => {
    const back = action.type === "back";
    if (!back && (action.type !== "move" || action.direction !== "left")) return false;
    if (back || !navigation.move(content, "left")) chips.querySelector<HTMLElement>("[aria-current='page']")?.focus();
    return true;
  } }));
  return <Page onAction={action => {
    if (action.type === "move" && section() === "saves" && content.contains(document.activeElement)) return true;
    if (action.type !== "back") return false;
    shell.navigate("/", true);
    return true;
  }}>
    <section class="sk-panel sk-sheet sk-settings">
      <div class="sk-chips">
        <nav ref={chips} class="sk-panel-scroll" aria-label="Settings">
          <For keyed={false} each={SECTIONS}>{item => <button type="button" class="sk-chip" aria-current={item().id === section() ? "page" : undefined} data-autofocus={item().id === section() || undefined}
            onFocus={() => setSection(item().id)} onClick={() => setSection(item().id)}><Icon name={item().icon} /><span>{item().title}</span></button>}</For>
        </nav>
        <ActionButton action="back" tone="red" label="Close" onClick={() => shell.navigate("/", true)} />
      </div>
      <div ref={content} class="sk-panel-scroll sk-settings-content">{active().content()}</div>
    </section>
  </Page>;
}
