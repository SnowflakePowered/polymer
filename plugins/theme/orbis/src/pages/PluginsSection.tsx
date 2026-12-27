import { For, Match, Show, Switch } from "solid-js";
import { createResource } from "@polymer-fe/solid/state";
import type { Plugin, PluginOption } from "@polymer-fe/frontend";
import { usePlugins } from "@polymer-fe/solid/settings";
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

/** The page of one plugin: what it is, then the options it declares. */
function PluginPage(props: { plugin: Plugin }) {
  const shell = useShell();
  const [options, { refetch }] = createResource(() => props.plugin, plugin => plugin.config());
  const configure = (option: PluginOption, value: unknown) => void props.plugin.configure(option.key, value).then(() => refetch()).catch(shell.fail);
  return <>
    <Row icon="extension" caption={`${props.plugin.class} plugin · ${props.plugin.id}`} label={`Version ${props.plugin.version}`} focusable />
    <Show when={options()} fallback={<Row icon="settings" busy={!options.error} label={options.error ? String(options.error) : "Loading settings…"} />}>
      <For keyed={false} each={options()} fallback={<Row icon="settings" label="This plugin has no settings." />}>{option => <Option option={option()} onChange={value => configure(option(), value)} />}</For>
    </Show>
  </>;
}

/** Every loaded plugin, each opening its own page. */
export function PluginsSection(props: DetailProps) {
  const shell = useShell();
  const plugins = usePlugins(shell.fail);
  return <>
    <LinkRow icon="extension" label="Manage plugins"
      onClick={() => void window.Polymer.plugin.manage().catch(shell.fail)} />
    <For each={plugins()}>{entry => <Show when={entry.options.length} fallback={<Row icon="extension" label={entry.plugin.name} />}>
      <LinkRow icon="extension" label={entry.plugin.name} onClick={() => props.onOpen({ id: entry.plugin.id, title: entry.plugin.name, content: () => <PluginPage plugin={entry.plugin} /> })} />
    </Show>}</For>
  </>;
}
