import { createResource } from "@polymer-fe/solid/state";
import { createSignal } from "solid-js";
import { Portal } from "@solidjs/web";
import type { ShaderPresetEntry } from "@polymer-fe/frontend";
import { PlatformShaders } from "@polymer-fe/frontend/shaders";
import { useShell } from "../../app/shell";
import { Icon } from "../../ui/controls";
import { SearchPanel } from "../../ui/search";

const SUGGESTED = "crt", EVERY = 0xffffffff;

/** Chooses the shader drawn over every game of the running game's platform. */
export function Shaders() {
  const shell = useShell();
  const [query, setQuery] = createSignal("");
  const [results] = createResource(() => query().trim() || SUGGESTED, text => PlatformShaders.search(text, EVERY), { initialValue: [] });
  const back = () => shell.update(state => { state.menu = "shaders"; });
  const choose = (entry: ShaderPresetEntry) => {
    void shell.shaders.apply(entry).then(setting => shell.update(state => { Object.assign(state.shader, setting); }), shell.fail);
    back();
  };
  return <Portal><SearchPanel full placeholder="Search shaders" text={query()} onText={setQuery} results={results()} idle="Suggested" empty={results.loading ? "" : "No shaders match your search."} onClose={back}>
    {entry => <button type="button" class="ob-found" onClick={() => choose(entry)}>
      <span class="ob-found-icon"><Icon name={shell.state.shader.preset === entry.relativePath ? "check" : "palette"} /></span>
      <span class="ob-found-name">{entry.name}</span>
      <span class="ob-found-note">{entry.category}</span>
    </button>}
  </SearchPanel></Portal>;
}
