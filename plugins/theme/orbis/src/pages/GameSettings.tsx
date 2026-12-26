import { For, Match, Show, Switch, batch, createEffect, createSignal, on, onCleanup, onMount } from "solid-js";
import { Portal } from "solid-js/web";
import type { EmulatorConfiguration } from "@polymer-fe/frontend";
import { useInputScope, useNavigation } from "@polymer-fe/solid/navigation";
import { useShell, type OptionValue } from "../app/shell";
import { ActionButton, CheckRow, CloseButton, CornerButton, Dialog, LinkRow, OptionStrip, Row } from "../ui/controls";
import { useSounds } from "../ui/sounds";
import { TouchScroll } from "../ui/scroll";

type Group = NonNullable<EmulatorConfiguration["configuration"]>["groups"][number];
type Option = Group["options"][number];

const LEAVE_MS = 250;

/** A row which opens a dialog to type a text or a number in. */
function Typed(props: { option: Option; value: OptionValue; onChange(value: OptionValue): void }) {
  const [text, setText] = createSignal<string | null>(null);
  const number = () => props.option.type === "int" || props.option.type === "float";
  const parse = (): OptionValue => {
    if (!number()) return text();
    const value = props.option.type === "int" ? Math.round(Number(text())) : Number(text());
    return Math.max(props.option.min ?? -Infinity, Math.min(props.option.max ?? Infinity, value));
  };
  const save = () => {
    const value = parse(), valid = !number() || text()!.trim() !== "" && Number.isFinite(value);
    setText(null);
    if (valid) props.onChange(value);
  };
  return <>
    <LinkRow icon="settings" label={props.option.title} value={String(props.value ?? "")} onClick={() => setText(String(props.value ?? ""))} />
    <Dialog open={text() !== null} title={props.option.title} onClose={() => setText(null)} buttons={<>
      <ActionButton label="Cancel" focusable onClick={() => setText(null)} />
      <ActionButton tone="cyan" label="OK" focusable onClick={save} />
    </>}>
      <Show when={props.option.description}><p>{props.option.description}</p></Show>
      <input class="ob-input" type="text" inputMode={number() ? "decimal" : "text"} aria-label={props.option.title} data-autofocus="" value={text()!}
        onInput={event => setText(event.currentTarget.value)} onKeyDown={event => { if (event.key === "Enter") save(); }} />
    </Dialog>
  </>;
}

function OptionRow(props: { option: Option; value: OptionValue; onChange(value: OptionValue): void }) {
  return <Switch fallback={<Typed {...props} />}>
    <Match when={props.option.type === "bool"}>
      <CheckRow icon="settings" label={props.option.title} caption={props.option.description} checked={props.value === true} onChange={props.onChange} />
    </Match>
    <Match when={props.option.type === "select"}>
      <OptionStrip icon="settings" label={props.option.title} value={String(props.value ?? "")} options={(props.option.choices ?? []).map(choice => ({ value: choice.key, label: choice.label }))} onChange={props.onChange} />
    </Match>
  </Switch>;
}

function SettingsBody(props: { path: string; unprepared: boolean; onClose(): void }) {
  let root!: HTMLElement, view!: HTMLDivElement;
  const shell = useShell(), sounds = useSounds(), navigation = useNavigation();
  const [opened, setOpened] = createSignal<string>();
  const [last, setLast] = createSignal<string>();
  const [leaving, setLeaving] = createSignal(false);
  const draft = () => shell.state.prepared[props.path]?.draft;
  const candidates = () => draft()?.candidates ?? [];
  const emulator = () => candidates().find(candidate => candidate.id === draft()!.selectedEmulator);
  const groups = () => emulator()?.configuration?.groups.filter(group => group.options.length) ?? [];
  const group = () => groups().find(({ key }) => key === opened());
  const open = (key?: string) => batch(() => { setLast(opened()); setOpened(key); });
  const close = () => {
    if (leaving()) return;
    setLeaving(true);
    setTimeout(props.onClose, LEAVE_MS);
  };
  shell.update("covered", true);
  sounds.play("dialog");
  onCleanup(() => shell.update("covered", false));
  onMount(() => {
    const scroll = new TouchScroll(view, shell.home.unit);
    createEffect(on(opened, () => {
      scroll.halt();
      requestAnimationFrame(() => (view.querySelector<HTMLElement>("[data-autofocus]") ?? navigation.items(view)[0])?.focus());
    }, { defer: true }));
  });
  useInputScope(() => ({ root, overlay: true, navigation: true, handle: action => {
    if (action.type !== "back") return false;
    if (group()) open();
    else close();
    return true;
  } }));
  return <section ref={root} class="ob-settings ob-sheet" role="dialog" aria-label="Settings" data-leaving={leaving() ? "" : undefined}>
    <CloseButton onClick={() => { sounds.play("cancel"); close(); }} />
    <h1 class="ob-settings-title">{group()?.title ?? "Settings"}</h1>
    <div ref={view} class="ob-settings-view">
      <Show when={group()} keyed fallback={<div class="ob-settings-list">
        <Show when={candidates().length} fallback={<Row icon="gamepad" label={draft() || props.unprepared ? "No installed emulator can run this game." : "Loading settings…"} />}>
          <OptionStrip icon="gamepad" label="Emulator" value={draft()!.selectedEmulator} options={candidates().map(({ id }) => ({ value: id, label: id }))} onChange={value => shell.selectEmulator(props.path, value)} />
        </Show>
        <For each={groups()}>{({ key, title }) => <LinkRow icon="settings" label={title} autofocus={key === last()} onClick={() => { sounds.play("decide"); open(key); }} />}</For>
      </div>}>{shown => <div class="ob-settings-list ob-settings-section">
        <Show when={shown.description}><p class="ob-settings-note">{shown.description}</p></Show>
        <For each={shown.options}>{option => <OptionRow option={option} value={emulator()?.userConfiguration[shown.key]?.[option.key] ?? option.default}
          onChange={value => shell.configure(props.path, shown.key, option.key, value)} />}</For>
      </div>}</Show>
    </div>
    <Show when={group()}><CornerButton onClick={() => open()} /></Show>
  </section>;
}

/** The settings of one game, slid over its LiveArea: the emulator it starts with, then the options of that emulator. */
export function GameSettings(props: { path: string; unprepared: boolean; onClose(): void }) {
  return <Portal><SettingsBody {...props} /></Portal>;
}
