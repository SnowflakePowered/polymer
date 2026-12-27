import { For, Match, Show, Switch, createSignal } from "solid-js";
import type { Plugin, PluginOption } from "@polymer-fe/frontend";
import { usePluginOptions, usePlugins } from "@polymer-fe/solid/settings";
import { useShell } from "../app/shell";
import { OptionStrip, Row } from "../ui/controls";

const BOOLEAN = [{ value: "true", label: "On" }, { value: "false", label: "Off" }];

function Option(props: { option: PluginOption; onChange(value: unknown): void }) {
  const choice = () => String(props.option.choices.findIndex(item => Object.is(item.value, props.option.value)));
  return <Switch fallback={<Row icon="settings" caption={props.option.display} label={String(props.option.value ?? "")} />}>
    <Match when={props.option.choices.length}>
      <OptionStrip label={props.option.display} value={choice()} options={props.option.choices.map((item, index) => ({ value: String(index), label: item.label }))}
        onChange={index => props.onChange(props.option.choices[Number(index)].value)} />
    </Match>
    <Match when={typeof props.option.default === "boolean"}>
      <OptionStrip label={props.option.display} value={String(props.option.value === true)} options={BOOLEAN} onChange={value => props.onChange(value === "true")} />
    </Match>
  </Switch>;
}

function OptionsList(props: { plugin: Plugin; initial: readonly PluginOption[] }) {
  const shell = useShell();
  const { options, configure } = usePluginOptions(props.plugin, shell.fail, props.initial);
  return <For each={options}>{option => <Option option={option} onChange={value => void configure(option, value)} />}</For>;
}

export function PluginSettingsSection() {
  const shell = useShell();
  const all = usePlugins(shell.fail);
  const plugins = () => all()?.filter(entry => entry.options.length);
  const [category, setCategory] = createSignal("");
  const [chosen, setChosen] = createSignal("");
  const categories = () => [...new Set((plugins() ?? []).map(entry => entry.plugin.class))];
  const shown = () => { const active = categories().includes(category()) ? category() : categories()[0]; return (plugins() ?? []).filter(entry => entry.plugin.class === active); };
  const current = () => shown().find(entry => entry.plugin.id === chosen()) ?? shown()[0];
  return <Show when={plugins()} fallback={<Row icon="extension" label="Loading plugin settings…" />}>
    <Show when={current()} keyed fallback={<Row icon="extension" label="No plugin has settings." />}>{entry => <>
      <OptionStrip label="Category" value={entry.plugin.class} options={categories().map(value => ({ value, label: value[0].toUpperCase() + value.slice(1) }))} onChange={setCategory} />
      <OptionStrip label="Plugin" value={entry.plugin.id} options={shown().map(item => ({ value: item.plugin.id, label: item.plugin.id }))} onChange={setChosen} />
      <OptionsList plugin={entry.plugin} initial={entry.options} />
    </>}</Show>
  </Show>;
}
