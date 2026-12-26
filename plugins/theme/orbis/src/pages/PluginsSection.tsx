import { For, Index, Match, Show, Switch, createResource } from "solid-js";
import type { Plugin, PluginOption } from "@polymer-fe/frontend";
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
    <Show when={options.latest} fallback={<Row icon="settings" busy={!options.error} label={options.error ? String(options.error) : "Loading settings…"} />}>
      <Index each={options.latest} fallback={<Row icon="settings" label="This plugin has no settings." />}>{option => <Option option={option()} onChange={value => configure(option(), value)} />}</Index>
    </Show>
  </>;
}

/** Every loaded plugin, each opening its own page. */
export function PluginsSection(props: DetailProps) {
  const shell = useShell();
  const plugins = [...window.Polymer.plugin.list()].sort((a, b) => a.name.localeCompare(b.name));
  return <>
    <LinkRow icon="extension" caption="Install, update or remove plugins" label="Manage plugins"
      onClick={() => void window.Polymer.plugin.manage().catch(shell.fail)} />
    <For each={plugins}>{plugin => <LinkRow icon="extension" caption={`${plugin.class} plugin`} label={plugin.name} value={plugin.version}
      onClick={() => props.onOpen({ id: plugin.id, title: plugin.name, content: () => <PluginPage plugin={plugin} /> })} />}</For>
  </>;
}
