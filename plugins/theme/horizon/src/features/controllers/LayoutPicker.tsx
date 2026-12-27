import { For, Show, createMemo, onMount } from "solid-js";
import type { InputLayout } from "@polymer-fe/frontend";
import { Icon, SettingRow, TextField, useNavigation } from "../../ui";
import { outlines } from "@polymer-fe/controller-assets/outlines";
import { OutlinePreview } from "./ButtonGuide";

export function LayoutPicker(props: {
  layouts: readonly InputLayout[]; value: string; query: string; scrollTop: number;
  onQuery(text: string): void; onValueChange(id: string): void; onSelect(id: string, scrollTop: number): void;
}) {
  const navigation = useNavigation();
  let root!: HTMLElement, results!: HTMLElement;
  onMount(() => { results.scrollTop = props.scrollTop; });
  const leave = (event: KeyboardEvent) => {
    const direction = event.key === "ArrowUp" ? "up" : event.key === "ArrowDown" ? "down" : undefined;
    if (!direction || !(event.target instanceof HTMLInputElement) || !navigation.move(root, direction)) return;
    event.preventDefault();
    navigation.focusChanged();
  };
  const matches = createMemo(() => {
    const text = props.query.trim().toLowerCase();
    return props.layouts.filter(layout => !text || [...layout.consoles, layout.name, layout.id].join(" ").toLowerCase().includes(text));
  });
  const current = createMemo(() => matches().find(layout => layout.id === props.value) ?? matches()[0]);
  return <div class="horizon-mapping-layout">
    <aside class="horizon-mapping-overview">
      <Show when={current()}>{layout => <>
        <Show when={outlines[layout().id]} fallback={<Icon name="gamepad" />}><OutlinePreview layoutId={layout().id} /></Show>
        <span>{layout().name}</span>
      </>}</Show>
    </aside>
    <section ref={root} class="horizon-layout-picker" aria-label="Layout" onKeyDown={leave}>
      <SettingRow><TextField label="Find a layout" value={props.query} placeholder="switch, playstation, ds" onValueChange={props.onQuery} /></SettingRow>
      <nav ref={results} class="horizon-layout-results" aria-label="Layouts">
        <For each={matches()} fallback={<p class="hz-description">{props.query.trim() ? `No layouts match “${props.query.trim()}”.` : "No layouts available."}</p>}>{layout =>
          <button type="button" class="horizon-layout-result" data-select-ring data-input-default={layout === current() ? "" : undefined}
            aria-current={layout === current() || undefined} onFocus={() => props.onValueChange(layout.id)} onClick={() => props.onSelect(layout.id, results.scrollTop)}>
            <span title={layout.consoles.join(", ")}>{layout.consoles.join(", ") || layout.name}</span>
            <Show when={layout.consoles.length}><span class="horizon-layout-controller" title={layout.name}>{layout.name}</span></Show>
          </button>}
        </For>
      </nav>
    </section>
  </div>;
}
