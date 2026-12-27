import { For, Match, Show, Switch, createEffect, createSignal, onSettled } from "solid-js";
import type { Plugin, PluginOption } from "@polymer-fe/frontend";
import { usePluginOptions, usePlugins } from "@polymer-fe/solid/settings";
import { useShell } from "../../app/shell";
import { Button, IconButton, DropdownField, Field, Icon, PluginIcon, Throbber, ToggleField, useInputScope } from "../../ui";

function ValueOption(props: { option: PluginOption; disabled: boolean; save(value: unknown): void }) {
  const [value, setValue] = createSignal("");
  createEffect(() => props.option.value, current => { setValue(String(current ?? "")); });
  const numeric = () => typeof props.option.default === "number";
  const parsed = () => numeric() ? Number(value()) : value();
  const invalid = () => numeric() && (!value().trim() || !Number.isFinite(parsed()));
  return <Field label={props.option.display} childrenBelow>
    <input class="mc-text-input" aria-label={props.option.display} inputmode={numeric() ? "decimal" : "text"} value={value()} aria-invalid={invalid() ? "true" : "false"} disabled={props.disabled} onInput={event => setValue(event.currentTarget.value)} />
    <Button disabled={props.disabled || invalid() || parsed() === props.option.value} onClick={() => props.save(parsed())}>Save</Button>
  </Field>;
}

function PluginPage(props: { plugin: Plugin; options: readonly PluginOption[]; back(): void }) {
  const shell = useShell();
  const settings = usePluginOptions(props.plugin, shell.fail, props.options);
  let root!: HTMLElement;
  useInputScope(() => ({ root, navigation: true, handle: action => {
    if (action.type !== "back") return false;
    props.back();
    return true;
  } }));
  onSettled(() => void requestAnimationFrame(() => root.querySelector<HTMLElement>("button")?.focus()));
  return <section ref={root} class="mc-plugin-settings">
    <header class="mc-plugin-heading"><IconButton icon="back" label="Back to plugins" onClick={props.back} /><h3 class="mc-section-title">{props.plugin.name}</h3></header>
    <Field label="Version" description={`${props.plugin.class} plugin`}><span class="mc-settings-version">{props.plugin.version}</span></Field>
    <Show when={!settings.loading()} fallback={<Throbber />}>
      <For each={settings.options} fallback={<Field label="No settings available" />}>{option => <Switch fallback={<Field label={option.display} description={String(option.value)} />}>
        <Match when={option.choices.length}>
          <DropdownField label={option.display} value={String(option.value)} disabled={settings.saving() !== null} options={option.choices.map(choice => ({ value: String(choice.value), label: choice.label }))}
            onChange={value => void settings.configure(option, option.choices.find(choice => String(choice.value) === value)?.value)} />
        </Match>
        <Match when={typeof option.default === "boolean"}>
          <ToggleField label={option.display} checked={option.value === true} disabled={settings.saving() !== null} onChange={checked => void settings.configure(option, checked)} />
        </Match>
        <Match when={typeof option.default === "string" || typeof option.default === "number"}>
          <ValueOption option={option} disabled={settings.saving() !== null} save={value => void settings.configure(option, value)} />
        </Match>
      </Switch>}</For>
    </Show>
  </section>;
}

export function PluginsSection() {
  const shell = useShell();
  const plugins = usePlugins(shell.fail);
  const [selected, setSelected] = createSignal<{ plugin: Plugin; options: readonly PluginOption[] } | null>(null);
  let root!: HTMLDivElement;
  const back = () => {
    const name = selected()?.plugin.name;
    setSelected(null);
    requestAnimationFrame(() => [...root.querySelectorAll<HTMLButtonElement>("button.mc-field")].find(button => button.querySelector(".mc-field-label")?.textContent === name)?.focus());
  };
  return <div ref={root}><Show when={selected()} keyed fallback={<>
    <Field label="Manage plugins" onActivate={() => void window.Polymer.plugin.manage().catch(shell.fail)} />
    <For each={plugins()}>{entry => <Field label={entry.plugin.name} onActivate={entry.options.length ? () => setSelected(entry) : undefined} icon={<PluginIcon pluginId={entry.plugin.id} fallback={<Icon name="info" />} />} />}</For>
  </>}>{entry => <PluginPage plugin={entry.plugin} options={entry.options} back={back} />}</Show></div>;
}
