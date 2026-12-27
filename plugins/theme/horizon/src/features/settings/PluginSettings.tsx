import { For, Match, Show, Switch, createEffect, createSignal, onSettled } from "solid-js";
import type { Plugin, PluginOption } from "@polymer-fe/frontend";
import { usePluginOptions, usePlugins } from "@polymer-fe/solid/settings";
import { ActionRow, Button, Section, Select, SettingRow, TextField, Toggle, useInputScope } from "../../ui";
import { useShell } from "../../app/shell-context";
import "./PluginSettings.css";

type Entry = { plugin: Plugin; options: readonly PluginOption[] };

function ValueOption(props: { option: PluginOption; disabled: boolean; save(value: unknown): void }) {
  const [value, setValue] = createSignal("");
  createEffect(() => props.option.value, current => { setValue(String(current ?? "")); });
  const numeric = () => typeof props.option.default === "number";
  const parsed = () => numeric() ? Number(value()) : value();
  const invalid = () => numeric() && (!value().trim() || !Number.isFinite(parsed()));
  return <div class="horizon-plugin-value">
    <TextField label={props.option.display} value={value()} readOnly={props.disabled} error={invalid() ? "Enter a number" : undefined} onValueChange={setValue} />
    <Button disabled={props.disabled || invalid() || parsed() === props.option.value} onClick={event => {
      event.currentTarget.parentElement?.querySelector("input")?.focus();
      props.save(parsed());
    }}>Save</Button>
  </div>;
}

function PluginPage(props: { entry: Entry; back(): void; failed(error: unknown): void }) {
  const settings = usePluginOptions(props.entry.plugin, props.failed, props.entry.options);
  let root!: HTMLElement;
  useInputScope(() => ({ root, handle: action => {
    if (action.type !== "back") return false;
    props.back();
    return true;
  } }));
  onSettled(() => void requestAnimationFrame(() => root.querySelector<HTMLElement>("button")?.focus()));
  return <section ref={root} class="horizon-plugin-settings">
    <ActionRow onClick={props.back}>Back to plugins</ActionRow>
    <Section title={props.entry.plugin.name} description={props.entry.plugin.version}>
      <Show when={!settings.loading()} fallback={<p role="status">Loading…</p>}>
        <For each={settings.options} fallback={<p>No settings available</p>}>{option => <SettingRow>
          <Switch fallback={<p>{option.display}: {String(option.value)}</p>}>
            <Match when={option.choices.length}>
              <Select label={option.display} value={String(option.value)} readOnly={settings.saving() !== null} items={option.choices.map(choice => ({ value: String(choice.value), label: choice.label }))}
                onValueChange={value => void settings.configure(option, option.choices.find(choice => String(choice.value) === value)?.value)} />
            </Match>
            <Match when={typeof option.default === "boolean"}>
              <Toggle label={option.display} checked={option.value === true} readOnly={settings.saving() !== null} onCheckedChange={checked => void settings.configure(option, checked)} />
            </Match>
            <Match when={typeof option.default === "string" || typeof option.default === "number"}>
              <ValueOption option={option} disabled={settings.saving() !== null} save={value => void settings.configure(option, value)} />
            </Match>
          </Switch>
        </SettingRow>}</For>
      </Show>
    </Section>
  </section>;
}

export function PluginSettings(props: { manage(): void }) {
  const shell = useShell();
  const failed = (error: unknown) => shell.setModel("error", error instanceof Error ? error.message : String(error));
  const plugins = usePlugins(failed);
  const [selected, setSelected] = createSignal<Entry | null>(null);
  let root!: HTMLDivElement;
  const back = () => {
    const name = selected()?.plugin.name;
    setSelected(null);
    requestAnimationFrame(() => [...root.querySelectorAll<HTMLButtonElement>("button[data-plugin]")].find(button => button.textContent === name)?.focus());
  };
  return <div ref={root}><Show when={selected()} keyed fallback={<Section title="Plugins">
    <ActionRow next data-manage-plugins onClick={props.manage}>Manage plugins</ActionRow>
    <Show when={plugins()} fallback={<p role="status">Loading…</p>}><For each={plugins()}>{entry =>
      <Show when={entry.options.length} fallback={<SettingRow>{entry.plugin.name}</SettingRow>}>
        <ActionRow next data-plugin={entry.plugin.id} onClick={() => setSelected(entry)}>{entry.plugin.name}</ActionRow>
      </Show>
    }</For></Show>
  </Section>}>{entry => <PluginPage entry={entry} back={back} failed={failed} />}</Show></div>;
}
