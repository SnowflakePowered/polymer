import { For, Show, createResource, createSignal } from "solid-js";
import type { PlatformShader } from "@polymer-fe/frontend/shaders";
import { useShell } from "../../app/shell";
import { ActionButton, CloseButton, Dialog, Icon } from "../../ui/controls";

const RESULTS = 40, SUGGESTED = "crt";

/** Chooses the shader drawn over every game of the running game's platform. */
export function Shaders() {
  const shell = useShell();
  const [query, setQuery] = createSignal("");
  const [results] = createResource(() => query().trim() || SUGGESTED, text => window.Polymer.shaders.search(text, { limit: RESULTS }), { initialValue: [] });
  const update = (pending: Promise<PlatformShader>) => void pending.then(setting => shell.update("shader", setting), shell.fail);
  const shader = () => shell.state.shader;
  const enabled = () => shader().enabled && !!shader().preset;
  const back = () => shell.update("menu", "pause");
  return <Dialog open title="Shader" class="ob-quick ob-savedata" onClose={back}>
    <CloseButton onClick={back} />
    <div class="ob-quick-row">
      <span class="ob-quick-icon"><Icon name="palette" /></span>
      <span class="ob-quick-label">{shader().preset?.split("/").pop()?.replace(/\.slangp$/i, "") ?? "No shader"}</span>
      <Show when={shader().preset}><ActionButton tone={enabled() ? "red" : "green"} label={enabled() ? "Turn off" : "Turn on"} focusable onClick={() => update(shell.shaders.setEnabled(!enabled()))} /></Show>
    </div>
    <p>Find a shader by name, such as crt, lcd or bezel.</p>
    <input class="ob-input" type="text" aria-label="Find a shader" data-autofocus="" value={query()} onInput={event => setQuery(event.currentTarget.value)} />
    <For each={results.latest} fallback={<Show when={!results.loading}><p>No shaders match your search.</p></Show>}>{entry =>
      <button type="button" class="ob-row ob-shader" onClick={() => update(shell.shaders.apply(entry))}>
        <span class="ob-row-text"><span>{entry.name}</span><small>{entry.category}</small></span>
        <Show when={shader().preset === entry.relativePath}><Icon name="check" /></Show>
      </button>}</For>
  </Dialog>;
}
