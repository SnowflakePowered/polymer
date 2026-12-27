import { For, Index, Show, createMemo, createSignal, onCleanup, onMount } from "solid-js";
import type { InputLayout } from "@polymer-fe/frontend";
import { BindingList } from "./BindingList";
import { SourceChip } from "./SourceChip";
import { outlines, type Callout, type Outline } from "@polymer-fe/controller-assets/outlines";
import type { PadFamily } from "@polymer-fe/controller-assets/pads";

type GuideProps = { onSelect(keys: readonly string[]): void; family: PadFamily; layout: InputLayout; bindings: Readonly<Record<string, string>>; overrides: Readonly<Record<string, string>> };

const PITCH = 1.35;
const ELBOW = 26;

function OutlineGuide(props: GuideProps & { outline: Outline }) {
  let root!: HTMLDivElement;
  const [size, setSize] = createSignal({ width: 0, height: 0 });
  onMount(() => {
    const measure = () => setSize({ width: root.clientWidth, height: root.clientHeight });
    const observer = new ResizeObserver(measure);
    observer.observe(root);
    measure();
    onCleanup(() => observer.disconnect());
  });
  const width = () => size().width;
  const height = () => size().height;
  const columns = createMemo(() => ({ left: props.outline.callouts.filter(callout => callout.side === "left"), right: props.outline.callouts.filter(callout => callout.side === "right") }));
  const chipWidth = () => Math.max(72, Math.min(120, width() * 0.14));
  const rows = () => Math.max(columns().left.length, columns().right.length);
  const pitch = () => Math.min(chipWidth() * .42 * PITCH, height() / rows());
  const chipHeight = () => Math.max(0, Math.min(chipWidth() * .42, pitch() - 4));
  const availableWidth = () => Math.max(0, Math.min(width() - 2 * (chipWidth() + Math.min(90, width() * .1)), width() * 0.5));
  const scale = () => Math.min(availableWidth() / props.outline.size[0], Math.max(0, height() - 8) / props.outline.size[1]);
  const outlineWidth = () => props.outline.size[0] * scale();
  const outlineHeight = () => props.outline.size[1] * scale();
  const originX = () => (width() - outlineWidth()) / 2;
  const originY = () => (height() - outlineHeight()) / 2;
  const changed = (callout: Callout) => callout.keys.some(key => key in props.overrides);
  const placed = createMemo(() => (["left", "right"] as const).flatMap(side => columns()[side].map((callout, index, all) => ({
    callout,
    x: side === "left" ? chipWidth() / 2 : width() - chipWidth() / 2,
    y: (height() - all.length * pitch()) / 2 + (index + 0.5) * pitch(),
  }))));
  const points = (item: ReturnType<typeof placed>[number]) => {
    const direction = item.callout.side === "left" ? 1 : -1;
    const edge = item.x + direction * chipWidth() / 2;
    return `${edge},${item.y} ${edge + direction * ELBOW},${item.y} ${originX() + item.callout.at[0] * scale()},${originY() + item.callout.at[1] * scale()}`;
  };

  return <div ref={root} class="horizon-button-guide" style={{ "--guide-rows": rows(), "--chip-height": `${chipHeight()}px` }}>
    <div class="horizon-guide-outline" innerHTML={props.outline.svg} style={{ left: `${originX()}px`, top: `${originY()}px`, width: `${outlineWidth()}px`, height: `${outlineHeight()}px` }} />
    <svg class="horizon-guide-lines" width={width()} height={height()} viewBox={`0 0 ${width()} ${height()}`}>
      <For each={placed()}>{item => <polyline points={points(item)} fill="none" stroke="currentColor" stroke-width="1" style={{ color: changed(item.callout) ? "var(--hz-action)" : "var(--hz-muted)" }} />}</For>
    </svg>
    <Index each={placed()}>{item => <button type="button" data-select-ring="frame" class="horizon-callout" onClick={() => props.onSelect(item().callout.keys)} data-changed={changed(item().callout) || undefined}
      style={{ left: `${item().x}px`, top: `${item().y}px`, width: `${chipWidth()}px`, height: `${chipHeight()}px` }}>
      <SourceChip family={props.family} sources={item().callout.keys.map(key => props.bindings[key] ?? "none")} />
    </button>}</Index>
  </div>;
}

export function ButtonGuide(props: GuideProps) {
  return <Show when={outlines[props.layout.id]} fallback={<BindingList {...props} />}>{outline => <OutlineGuide {...props} outline={outline()} />}</Show>;
}

export function OutlinePreview(props: { layoutId: string }) {
  return <div class="horizon-outline-preview" innerHTML={outlines[props.layoutId]?.svg ?? ""} />;
}
