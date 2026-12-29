import { For, Show, createEffect, createMemo, createSignal } from "solid-js";
import { createResource } from "@polymer-fe/solid/state";
import { PlatformShaders, type PlatformShader } from "@polymer-fe/frontend/shaders";
import { platformName, useShell } from "../../app/shell";
import { ActionButton, Dialog, Row } from "../../ui/controls";
import { Keyboard } from "./Keyboard";

type Selection = { category: string } | { query: string };
const PAGE_SIZE = 30;
const INPUT_SIZES = [[160, 144], [240, 160], [256, 224], [256, 240], [320, 224], [320, 240], [480, 272], [640, 480]] as const;

export function Shaders() {
  const shell = useShell();
  const shader = () => shell.state.shader;
  const platform = () => shell.state.launch?.request.machine ?? shell.state.draft?.platform;
  const [library] = createResource(() => PlatformShaders.list(), { initialValue: [] });
  const categories = createMemo(() => [...new Set(library().map(entry => entry.category.split("/")[0]))].sort());
  const [selection, select] = createSignal<Selection>();
  const [typing, setTyping] = createSignal(false);
  const [sizing, setSizing] = createSignal<"list" | "custom">();
  const sizeLabel = (size: PlatformShader["inputSize"]) => {
    if (size === "capture") return "Captured frame";
    if (size) return size.join(" × ");
    return `Auto · ${shell.shaders.automaticInputSize()?.join(" × ") ?? "Captured frame"}`;
  };
  const setSize = (size: PlatformShader["inputSize"]) => {
    setSizing(undefined);
    void update(() => shell.shaders.setInputSize(size));
  };
  const [busy, setBusy] = createSignal(false);
  const close = () => shell.update(state => { state.menu = "pause"; });
  const update = async (change: () => Promise<PlatformShader>) => {
    if (busy()) return;
    setBusy(true);
    try {
      const setting = await change();
      shell.update(state => { state.shader = setting; });
      select(undefined);
    } catch (error) { shell.fail(error); } finally { setBusy(false); }
  };

  return <>
    <Dialog open={!selection() && !typing() && !sizing()} title="Shaders" onClose={close} buttons={<ActionButton action="back" label="Back" focusable onClick={close} />}>
      <Row icon="palette" caption={platformName(platform() ?? "")} label={busy() ? "Applying…" : PlatformShaders.presetName(shader().preset)}>
        <Show when={shader().preset}>
          <ActionButton tone={shader().enabled ? "green" : "gray"} label={shader().enabled ? "On" : "Off"} focusable onClick={() => void update(() => shell.shaders.setEnabled(!shader().enabled))} />
          <ActionButton label="Clear" focusable onClick={() => void update(() => shell.shaders.clear())} />
        </Show>
      </Row>
      <Row icon="settings" caption="Input resolution" label={sizeLabel(shader().inputSize)} onActivate={() => setSizing("list")} />
      <ActionButton icon="search" tone="cyan" label="Search shaders" focusable data-autofocus onClick={() => setTyping(true)} />
      <Show when={!categories().length}><p>{library.loading ? "Loading shaders…" : library.error?.message ?? "No shader presets installed."}</p></Show>
      <For each={categories()}>{category => <Row icon="folder" label={category || "Other"} onActivate={() => select({ category })} />}</For>
    </Dialog>
    <Dialog open={sizing() === "list"} title="Input resolution" onClose={() => setSizing(undefined)}
      buttons={<ActionButton action="back" label="Back" focusable onClick={() => setSizing(undefined)} />}>
      <For each={[undefined, "capture" as const, ...INPUT_SIZES]}>{size =>
        <Row icon={sizeLabel(size) === sizeLabel(shader().inputSize) ? "palette" : undefined} label={sizeLabel(size)} onActivate={() => setSize(size)} />
      }</For>
      <Row label="Custom…" onActivate={() => setSizing("custom")} />
    </Dialog>
    <Show when={sizing() === "custom"}><Keyboard request={{ id: 0, kind: "keyboard", title: "Input resolution", text: "Width x height, e.g. 320x240", initialText: "", error: null, buttons: [] }}
      onFinish={(result, text) => {
        setSizing("list");
        if (result !== "submit") return;
        const match = /^(\d{1,4})\s*[x×, ]\s*(\d{1,4})$/i.exec(text.trim());
        const width = Number(match?.[1]), height = Number(match?.[2]);
        if (width > 0 && height > 0 && Math.max(width, height) <= 4096) setSize([width, height]);
        else shell.fail(new Error("Enter width x height between 1 and 4096 pixels."));
      }} /></Show>
    <Show when={typing()}><Keyboard request={{ id: 0, kind: "keyboard", title: "Search shaders", text: "crt, lcd, bezel", initialText: "", error: null, buttons: [] }}
      onFinish={(result, text) => { setTyping(false); if (result === "submit" && text.trim()) select({ query: text.trim() }); }} /></Show>
    <Show when={selection()} keyed>{choice => {
      const back = () => select(undefined);
      const [limit, setLimit] = createSignal(PAGE_SIZE);
      const [results] = createResource(() => "query" in choice
        ? PlatformShaders.search(choice.query, 0xffffffff)
        : library().filter(entry => entry.category.split("/")[0] === choice.category), { initialValue: [] });
      createEffect(() => results().length && limit(), count => {
        if (count) requestAnimationFrame(() => document.querySelectorAll<HTMLElement>(".sk-shader-results .sk-row")[count - PAGE_SIZE]?.focus());
      });
      return <Dialog open class="sk-shader-results" title={busy() ? "Applying…" : "query" in choice ? choice.query : choice.category || "Other"} onClose={back}
        buttons={<ActionButton action="back" label="Back" focusable onClick={back} />}>
        <Show when={!results().length}><p>{results.loading ? "Searching…" : results.error?.message ?? "No matching shaders."}</p></Show>
        <For each={results().slice(0, limit())}>{entry =>
          <Row caption={entry.category} label={entry.name} icon={entry.relativePath === shader().preset ? "palette" : undefined}
            onActivate={() => void update(() => shell.shaders.apply(entry))} />
        }</For>
        <Show when={results().length > limit()}><ActionButton label="Show more" focusable onClick={() => setLimit(limit() + PAGE_SIZE)} /></Show>
      </Dialog>;
    }}</Show>
  </>;
}
