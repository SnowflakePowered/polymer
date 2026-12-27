import { For, Show } from "solid-js";
import type { InputLayout } from "@polymer-fe/frontend";
import { SourceChip } from "./SourceChip";
import type { PadFamily } from "@polymer-fe/controller-assets/pads";

const GROUPS: readonly (readonly [string, readonly string[]])[] = [
  ["Buttons", ["Button"]],
  ["D-pad", ["Directional"]],
  ["Sticks", ["AxisPositive", "AxisNegative"]],
  ["Triggers", ["Trigger"]],
];

export function BindingList(props: { onSelect(keys: readonly string[]): void; family: PadFamily; layout: InputLayout; bindings: Readonly<Record<string, string>>; overrides: Readonly<Record<string, string>> }) {
  return <div class="horizon-binding-list">
    <For each={GROUPS}>{([title, kinds]) => {
      const elements = () => props.layout.elements.filter(element => kinds.includes(element.kind));
      return <Show when={elements().length}><section class="horizon-binding-group">
        <h3>{title}</h3>
        <For each={elements()}>{element => <button type="button" data-select-ring class="horizon-binding-row" onClick={() => props.onSelect([element.key])} data-changed={element.key in props.overrides || undefined}>
          <span>{element.label}</span>
          <span class="horizon-callout"><SourceChip family={props.family} sources={[props.bindings[element.key] ?? "none"]} /></span>
        </button>}</For>
      </section></Show>;
    }}</For>
  </div>;
}
