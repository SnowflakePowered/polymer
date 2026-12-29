import { For, Match, Show, Switch, createSignal } from "solid-js";
import type { ConfigurationLayoutOption, EmulatorConfiguration } from "@polymer-fe/frontend";
import { emulatorName } from "@polymer-fe/frontend/emulators";
import { useShell } from "../app/shell";
import { ActionButton, Dialog, OptionStrip, Row, Slider } from "../ui/controls";

type Value = ConfigurationLayoutOption["default"];
const BOOLEAN = [{ value: "true", label: "On" }, { value: "false", label: "Off" }];

function EditValue(props: { option: ConfigurationLayoutOption; value: Value; onChange(value: Value): void }) {
  const [text, setText] = createSignal<string | null>(null);
  const numeric = () => props.option.type === "int" || props.option.type === "float";
  const valid = () => {
    if (!numeric()) return true;
    const n = Number(text());
    return !!text()?.trim() && Number.isFinite(n) && (props.option.type !== "int" || Number.isInteger(n))
      && n >= (props.option.min ?? -Infinity) && n <= (props.option.max ?? Infinity);
  };
  const save = () => {
    if (!valid()) return;
    props.onChange(numeric() ? Number(text()) : text());
    setText(null);
  };
  return <>
    <Row caption={props.option.title} label={String(props.value ?? "") || "Set value"} onActivate={() => setText(String(props.value ?? ""))} />
    <Dialog open={text() !== null} title={props.option.title} onClose={() => setText(null)} buttons={<>
      <ActionButton label="Cancel" focusable onClick={() => setText(null)} />
      <ActionButton label="Save" tone="cyan" focusable onClick={save} />
    </>}>
      <Show when={props.option.description}><p>{props.option.description}</p></Show>
      <div class="sk-name-row"><input data-autofocus aria-label={props.option.title} inputmode={numeric() ? "decimal" : "text"} value={text() ?? ""}
        onInput={event => setText(event.currentTarget.value)} onKeyDown={event => { if (event.key === "Enter") save(); }} /></div>
      <Show when={!valid()}><p>Enter {props.option.type === "int" ? "a whole number" : "a number"}{props.option.min != null && ` ≥ ${props.option.min}`}{props.option.max != null && ` ≤ ${props.option.max}`}.</p></Show>
    </Dialog>
  </>;
}

function Option(props: { group: string; option: ConfigurationLayoutOption; value: Value }) {
  const shell = useShell();
  const [pending, setPending] = createSignal<Value>();
  const value = () => pending() ?? props.value;
  let revision = 0;
  const change = async (next: Value) => {
    const current = ++revision;
    setPending(next);
    await shell.configure(props.group, props.option.key, next);
    if (current === revision) setPending(undefined);
  };
  return <Switch fallback={<EditValue option={props.option} value={value()} onChange={change} />}>
    <Match when={props.option.type === "bool"}>
      <OptionStrip label={props.option.title} value={String(value() === true)} options={BOOLEAN} onChange={next => change(next === "true")} />
    </Match>
    <Match when={props.option.choices?.length}>
      <OptionStrip label={props.option.title} value={String(value())} options={props.option.choices!.map(item => ({ value: item.key, label: item.label }))}
        onChange={next => change(props.option.type === "int" || props.option.type === "float" ? Number(next) : next)} />
    </Match>
    <Match when={props.option.type === "int" && props.option.min != null && props.option.max != null}>
      <Slider label={props.option.title} value={Number(value())} min={props.option.min!} max={props.option.max!} step={1} onChange={change} />
    </Match>
  </Switch>;
}

export function EmulatorSettings(props: { emulator: EmulatorConfiguration }) {
  const groups = () => props.emulator.configuration?.groups.filter(group => group.options.length);
  return <>
    <h3 class="sk-emulator-name">{emulatorName(props.emulator.id)}</h3>
    <For each={groups()} fallback={<p>This emulator has no settings for this game.</p>}>{group => <>
      <h2 class="sk-heading">{group.title}</h2>
      <Show when={group.description}><small>{group.description}</small></Show>
      <For each={group.options}>{option => <Option group={group.key} option={option}
        value={props.emulator.userConfiguration[group.key]?.[option.key] ?? option.default} />}</For>
    </>}</For>
  </>;
}
