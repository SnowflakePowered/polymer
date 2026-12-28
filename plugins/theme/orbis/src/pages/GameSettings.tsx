import { For, Match, Show, Switch, createSignal, onSettled } from "solid-js";
import { Portal } from "@solidjs/web";
import type { EmulatorConfiguration } from "@polymer-fe/frontend";
import { useInputScope } from "@polymer-fe/solid/navigation";
import { emulatorName } from "@polymer-fe/frontend/emulators";
import { useShell, type OptionValue } from "../app/shell";
import { ActionButton, CheckRow, CloseButton, Dialog, LinkRow, OptionStrip, Row } from "../ui/controls";
import { useSounds } from "../ui/sounds";
import { PageStack, Pages, type Detail } from "../ui/stack";

type Group = NonNullable<EmulatorConfiguration["configuration"]>["groups"][number];
type Option = Group["options"][number];

const SHEET = { opacity: [0, 1], transform: ["translateY(100%)", "translateY(0%)"] };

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
      <input class="ob-input" type="text" inputmode={number() ? "decimal" : "text"} aria-label={props.option.title} data-autofocus="" value={text()!}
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
  let root!: HTMLElement;
  const shell = useShell(), sounds = useSounds();
  let slide: Animation;
  const draft = () => shell.state.prepared[props.path]?.draft;
  const candidates = () => draft()?.candidates ?? [];
  const emulator = () => candidates().find(candidate => candidate.id === draft()!.selectedEmulator);
  const groups = () => emulator()?.configuration?.groups.filter(group => group.options.length) ?? [];
  const waiting = () => !draft() && !props.unprepared;
  const options = (group: Group): Detail => ({ id: group.key, title: group.title, content: () => <>
    <Show when={group.description}><p class="ob-settings-note">{group.description}</p></Show>
    <For each={group.options}>{option => <OptionRow option={option} value={emulator()?.userConfiguration[group.key]?.[option.key] ?? option.default}
      onChange={value => shell.configure(props.path, group.key, option.key, value)} />}</For>
  </> });
  const pages = new Pages({ id: "settings", title: "Settings", content: stack => <>
    <Show when={candidates().length} fallback={<Row icon="gamepad" busy={waiting()} label={waiting() ? "Loading settings…" : "No installed emulator can run this game."} />}>
      <OptionStrip icon="gamepad" label="Emulator" value={draft()!.selectedEmulator} options={candidates().map(({ id }) => ({ value: id, label: emulatorName(id) }))} onChange={value => shell.selectEmulator(props.path, value)} />
    </Show>
    <For each={groups()}>{group => <LinkRow icon="settings" label={group.title} onClick={() => stack.onOpen(options(group))} />}</For>
  </> });
  const close = () => {
    if (slide.playbackRate < 0) return;
    slide.updatePlaybackRate(-300 / 250);
    slide.play();
    slide.onfinish = props.onClose;
  };
  sounds.play("dialog");
  onSettled(() => {
    slide = root.animate(SHEET, { duration: 300, easing: "ease-out" });
    shell.update(state => { state.covered = true; });
    return () => {
      slide.cancel();
      queueMicrotask(() => shell.update(state => { state.covered = false; }));
    };
  });
  useInputScope(() => ({ root, overlay: true, navigation: true, handle: action => {
    if (action.type !== "back") return false;
    if (!pages.back()) close();
    return true;
  } }));
  return <section ref={root} class="ob-settings ob-sheet" role="dialog" aria-label="Settings">
    <PageStack pages={pages} corner={false} onBack={() => pages.back()} />
    <CloseButton onClick={() => { sounds.play("cancel"); close(); }} />
  </section>;
}

/** The settings of one game, slid over its LiveArea: the emulator it starts with, then the options of that emulator. */
export function GameSettings(props: { path: string; unprepared: boolean; onClose(): void }) {
  return <Portal><SettingsBody {...props} /></Portal>;
}
