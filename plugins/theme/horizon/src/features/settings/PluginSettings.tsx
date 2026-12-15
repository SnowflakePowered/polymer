import { For, Match, Show, Switch, createResource } from "solid-js";
import type { Plugin, PluginOption } from "@polymer-fe/frontend";
import { Section, Select, SettingRow, Toggle } from "../../ui";
import { useShell } from "../../app/shell-context";
import "./PluginSettings.css";

const classes = ["service", "scraper", "platform", "migration", "emulator"];

export function PluginSettings() {
  const shell = useShell();
  const [plugins, { refetch }] = createResource(async () => {
    const entries = await Promise.all(window.Polymer.plugin.list().map(async (plugin) => ({ plugin, options: await plugin.config() })));
    const configurable = entries.filter((entry) => entry.options.length);
    const order = [...new Set([...classes, ...configurable.map((entry) => entry.plugin.class)])];
    return order
      .map((name) => ({ name, entries: configurable.filter((entry) => entry.plugin.class === name).sort((a, b) => a.plugin.name.localeCompare(b.plugin.name)) }))
      .filter((group) => group.entries.length);
  });
  const configure = (plugin: Plugin, option: PluginOption, value: unknown) => {
    void plugin.configure(option.key, value)
      .then(() => refetch())
      .catch((error) => shell.setModel("error", error instanceof Error ? error.message : String(error)));
  };
  return <Show when={plugins()} fallback={<p role="status">Loading…</p>}>
    <For each={plugins()} fallback={<Section title="Plugins" description="No plugin has settings." />}>{(group) =>
      <Section title={`${group.name[0].toUpperCase()}${group.name.slice(1)} plugins`}>
        <For each={group.entries}>{({ plugin, options }) => <div class="horizon-plugin-settings">
          <h3>{plugin.name} <span>{plugin.version}</span></h3>
          <div><For each={options}>{(option) => <SettingRow>
            <Switch fallback={<p>{option.display}: {String(option.value)}</p>}>
              <Match when={option.choices.length}>
                <Select
                  label={option.display}
                  value={String(option.value)}
                  items={option.choices.map((choice) => ({ value: String(choice.value), label: choice.label }))}
                  onValueChange={(value) => configure(plugin, option, option.choices.find((choice) => String(choice.value) === value)?.value)}
                />
              </Match>
              <Match when={typeof option.default === "boolean"}>
                <Toggle label={option.display} checked={option.value === true} onCheckedChange={(checked) => configure(plugin, option, checked)} />
              </Match>
            </Switch>
          </SettingRow>}</For></div>
        </div>}</For>
      </Section>}</For>
  </Show>;
}
