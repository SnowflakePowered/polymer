import { For, Show } from "solid-js";
import type { InputLayout } from "@polymer-fe/frontend";
import { isMotion, sourceLabel } from "@polymer-fe/frontend/mapping";
import { keyGlyph } from "@polymer-fe/controller-assets/keys";
import { outlines, type Callout, type Outline } from "@polymer-fe/controller-assets/outlines";
import { padGlyph, type PadFamily } from "@polymer-fe/controller-assets/pads";

export const describe = (source: string | undefined) => !source || source === "none" ? "None"
  : isMotion(source) ? sourceLabel(source).toUpperCase() : source.replace(/^key\.(Key|Digit)?/, "").replace(/^mouse\.button\./, "Mouse ").replace(/^button\./, "").replace(/^directional\./, "D-pad ").replace(/^analog\.stick\./, "Stick ").replaceAll(".", " ").toUpperCase();

/** What a button is assigned to: the marks of its inputs, or their names where they have none. */
export function Assigned(props: { family: PadFamily; sources: readonly (string | undefined)[] }) {
  const marks = () => {
    const known = new Map(props.sources.map(source => [source && (keyGlyph(source) ?? padGlyph(props.family, source)) || describe(source), source]));
    return [...known].slice(0, 4).map(([mark, source]) => ({ image: mark === describe(source) ? undefined : mark, name: describe(source) }));
  };
  return <span class="ob-assigned"><For each={marks()}>{mark => <Show when={mark.image} fallback={<span>{mark.name}</span>}>{image => <img src={image()} alt={mark.name} />}</Show>}</For></span>;
}

const WIDTH = 832, LABEL = 96, PITCH = 40, ELBOW = 24, PAD_WIDTH = 400, PAD_HEIGHT = 288;

function Drawing(props: { outline: Outline; family: PadFamily; bindings: Readonly<Record<string, string>> }) {
  const sides = { left: props.outline.callouts.filter(callout => callout.side === "left"), right: props.outline.callouts.filter(callout => callout.side === "right") };
  const [width, height] = props.outline.size, scale = Math.min(PAD_WIDTH / width, PAD_HEIGHT / height);
  const tall = Math.max(height * scale, PITCH * Math.max(sides.left.length, sides.right.length));
  const left = (WIDTH - width * scale) / 2, top = (tall - height * scale) / 2;
  const labels = (["left", "right"] as const).flatMap(side => sides[side].map((callout: Callout, index, all) => ({ callout, side, y: tall / 2 + (index - (all.length - 1) / 2) * PITCH })));
  const line = ({ callout, side, y }: (typeof labels)[number]) => {
    const [edge, elbow] = side === "left" ? [LABEL, LABEL + ELBOW] : [WIDTH - LABEL, WIDTH - LABEL - ELBOW];
    return `${edge},${y} ${elbow},${y} ${left + callout.at[0] * scale},${top + callout.at[1] * scale}`;
  };
  const rem = (pixels: number) => `${pixels / 16}rem`;
  return <div class="ob-assignments" style={{ width: rem(WIDTH), height: rem(tall) }}>
    <div class="ob-assignments-pad" innerHTML={props.outline.svg} style={{ left: rem(left), top: rem(top), width: rem(width * scale), height: rem(height * scale) }} />
    <svg viewBox={`0 0 ${WIDTH} ${tall}`} aria-hidden="true"><For each={labels}>{label => <polyline points={line(label)} fill="none" stroke="#ffffff" stroke-opacity="0.7" stroke-width="1.5" />}</For></svg>
    <For each={labels}>{label => <div class="ob-assignments-label" style={{ left: rem(label.side === "left" ? 0 : WIDTH - LABEL), top: rem(label.y - PITCH / 2 + 3), width: rem(LABEL), height: rem(PITCH - 6) }}>
      <Assigned family={props.family} sources={label.callout.keys.map(key => props.bindings[key])} />
    </div>}</For>
  </div>;
}

/** The controller of a layout with a line from each of its buttons to what it is assigned to. */
export function AssignmentPicture(props: { layout: InputLayout; family: PadFamily; bindings: Readonly<Record<string, string>> }) {
  return <Show when={outlines[props.layout.id]}>{outline => <Drawing outline={outline()} family={props.family} bindings={props.bindings} />}</Show>;
}
