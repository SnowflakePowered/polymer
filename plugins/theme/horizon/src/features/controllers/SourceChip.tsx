import { For, Show } from "solid-js";
import { keyGlyph } from "@polymer-fe/controller-assets/keys";
import { padGlyph, type PadFamily } from "@polymer-fe/controller-assets/pads";
import { sourceLabel } from "@polymer-fe/frontend/mapping";

function Single(props: { source: string; family: PadFamily }) {
  const image = () => padGlyph(props.family, props.source) ?? keyGlyph(props.source);
  return <Show when={image()} fallback={<kbd>{sourceLabel(props.source)}</kbd>}>{src => <img class="hz-button-glyph" src={src()} alt={sourceLabel(props.source)} />}</Show>;
}

export function SourceChip(props: { sources: readonly string[]; family: PadFamily }) {
  const grouped = () => new Set(props.sources.map(source => padGlyph(props.family, source) ?? keyGlyph(source) ?? sourceLabel(source))).size > 1;
  return <Show when={grouped()} fallback={<Single source={props.sources[0] ?? "none"} family={props.family} />}>
    <span class="horizon-source-cluster"><For each={props.sources}>{source => <Single source={source} family={props.family} />}</For></span>
  </Show>;
}
