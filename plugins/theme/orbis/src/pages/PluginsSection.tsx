import { For, Match, Show, Switch } from "solid-js";
import type { Plugin, PluginOption } from "@polymer-fe/frontend";
import { usePluginOptions, usePlugins } from "@polymer-fe/solid/settings";
import { useShell } from "../app/shell";
import { LinkRow, OptionStrip, Row } from "../ui/controls";
import type { DetailProps } from "../ui/stack";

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

function PluginPage(props: { plugin: Plugin; initial: readonly PluginOption[] }) {
  const shell = useShell();
  const { options, loading, configure } = usePluginOptions(props.plugin, shell.fail, props.initial);
  return <>
    <Row icon="extension" caption={`${props.plugin.class} plugin · ${props.plugin.id}`} label={`Version ${props.plugin.version}`} focusable />
    <Show when={!loading()} fallback={<Row icon="settings" busy label="Loading settings…" />}>
      <For each={options} fallback={<Row icon="settings" label="This plugin has no settings." />}>{option => <Option option={option} onChange={value => void configure(option, value)} />}</For>
    </Show>
  </>;
}

export function PluginsSection(props: DetailProps) {
  const shell = useShell();
  const plugins = usePlugins(shell.fail);
  return <>
    <LinkRow icon="extension" label="Manage plugins"
      onClick={() => void window.Polymer.plugin.manage().catch(shell.fail)} />
    <For each={plugins()}>{entry => <Show when={entry.options.length} fallback={<Row icon="extension" label={entry.plugin.name} />}>
      <LinkRow icon="extension" label={entry.plugin.name} onClick={() => props.onOpen({ id: entry.plugin.id, title: entry.plugin.name, content: () => <PluginPage plugin={entry.plugin} initial={entry.options} /> })} />
    </Show>}</For>
  </>;
}
