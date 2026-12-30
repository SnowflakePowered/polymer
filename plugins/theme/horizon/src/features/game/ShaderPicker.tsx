import { For, Show, createSignal, onSettled } from "solid-js";
import { createResource } from "@polymer-fe/solid/state";
import { INPUT_SIZE_PROMPT, PlatformShaders, type PlatformShader } from "@polymer-fe/frontend/shaders";
import { useShell } from "../../app/shell-context";
import { ActionHints, ActionRow, Button, Select, SettingRow, TextField, Toggle, useInputScope, useNavigation } from "../../ui";
import { SoftwareKeyboard } from "./SoftwareKeyboard";
import "./ShaderPicker.css";

const RESULT_LIMIT = 30;
const VERTICAL = { ArrowUp: "up", ArrowDown: "down" } as const;

export function ShaderPanel() {
  const shell = useShell();
  const [choosing, setChoosing] = createSignal(false);
  const [query, setQuery] = createSignal("");
  const [typing, setTyping] = createSignal(false);
  const [sizing, setSizing] = createSignal(false);
  const search = () => choosing() ? query().trim() || "crt" : false;
  const [results] = createResource(search, text => PlatformShaders.search(text, RESULT_LIMIT), { initialValue: [] });
  const update = (pending: Promise<PlatformShader>, closePicker = false) => pending.then(setting => {
    shell.setModel(state => { Object.assign(state.shader, setting); });
    if (closePicker) setChoosing(false);
  }, error => console.error("Failed to change shader", error));
  const chooseSize = (value: string | null) => {
    if (value === "custom") setSizing(true);
    else if (value) void update(shell.shaders.selectInput(value));
  };
  const current = () => shell.model.shader.preset ? PlatformShaders.presetName(shell.model.shader.preset) : undefined;
  const navigation = useNavigation();
  let panel!: HTMLDivElement;
  const [browser, setBrowser] = createSignal<HTMLDivElement>();
  useInputScope(() => ({
    root: browser(), enabled: choosing(), overlay: true, navigation: true,
    returnFocus: () => panel.querySelector(".hz-action-row"),
    initialFocus: () => browser()?.querySelector("button"),
    hints: () => [{ action: "back", label: "Back" }, { action: "activate", label: "OK" }],
    handle: action => {
      if (action.type === "back") { setChoosing(false); return true; }
      if (action.origin !== "controller" || action.type !== "activate" || !document.activeElement?.matches(".horizon-shader-browser input")) return false;
      setTyping(true);
      return true;
    },
  }));
  onSettled(() => {
    const keydown = (event: KeyboardEvent) => {
      const direction = VERTICAL[event.key as keyof typeof VERTICAL];
      if (!direction || !(event.target instanceof Element && event.target.closest(".horizon-shader-browser input")) || !browser() || !navigation.move(browser()!, direction)) return;
      event.preventDefault();
      navigation.focusChanged();
    };
    window.addEventListener("keydown", keydown);
    return () => window.removeEventListener("keydown", keydown);
  });
  return <div ref={panel} class="horizon-shader-panel">
    <h2 class="horizon-shader-heading">Shader</h2>
    <SettingRow description={current() ?? "No shader selected"}>
      <Toggle label="Shader" checked={shell.model.shader.enabled && !!shell.model.shader.preset} disabled={!shell.model.shader.preset} onCheckedChange={enabled => update(shell.shaders.setEnabled(enabled))} />
    </SettingRow>
    <SettingRow><Select label="Input resolution" value={PlatformShaders.inputKey(shell.model.shader.inputSize)}
      items={shell.shaders.inputChoices(shell.model.shader)} onValueChange={chooseSize} /></SettingRow>
    <ActionRow next onClick={() => setChoosing(true)}>Choose shader</ActionRow>
    <Show when={choosing()}>
      <div ref={setBrowser} class="horizon-shader-browser" role="dialog" aria-label="Choose shader">
        <header><Button data-input-default onClick={() => setChoosing(false)}>Back</Button><h2>Choose shader</h2></header>
        <TextField label="Find a shader" value={query()} placeholder="crt, lcd, bezel" onValueChange={setQuery} />
        <div class="horizon-shader-results" role="list" aria-label="Shaders" aria-busy={results.loading ? "true" : undefined}>
          <Show when={results().length || results.loading} fallback={<p class="hz-description">No shaders match “{search()}”.</p>}>
            <For each={results()}>{entry =>
              <button type="button" role="listitem" class="horizon-shader-result" data-select-ring aria-current={shell.model.shader.preset === entry.relativePath ? "true" : undefined} onClick={() => void update(shell.shaders.apply(entry), true)}>
                <span>{entry.name}</span><small>{entry.category}</small>
              </button>
            }</For>
          </Show>
        </div>
        <ActionHints />
      </div>
    </Show>
    <Show when={sizing()}><SoftwareKeyboard request={INPUT_SIZE_PROMPT} onFinish={(result, text) => {
      setSizing(false);
      if (result === "submit") void update(shell.shaders.selectInput(text));
    }} /></Show>
    <Show when={typing()}><SoftwareKeyboard request={{ id: 0, kind: "keyboard", title: "Find a shader", text: "crt, lcd, bezel", initialText: query(), error: null, buttons: [] }} onFinish={(result, text) => { setTyping(false); if (result === "submit") setQuery(text); }} /></Show>
  </div>;
}
