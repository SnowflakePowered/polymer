import { For, createEffect, createSignal, type Accessor } from "solid-js";
import type { JSX } from "@solidjs/web";
import { useInputScope } from "@polymer-fe/solid/navigation";

export function ChoiceStrip<T>(props: {
  label: string;
  options: readonly T[];
  value: T;
  name(value: T): string;
  onChange(value: T): void;
  children(value: T, index: Accessor<number>): JSX.Element;
}) {
  let row!: HTMLDivElement;
  const [focus, setFocus] = createSignal<number>();
  const focused = () => props.options[focus() ?? -1] ?? props.value;
  const reveal = (button?: HTMLElement) => {
    if (!button) return;
    const rect = button.getBoundingClientRect(), bounds = row.getBoundingClientRect();
    const center = rect.left - bounds.left + rect.width / 2;
    if (center < button.offsetWidth || center > row.clientWidth - button.offsetWidth) {
      row.scrollLeft += center - row.clientWidth / 2;
    }
  };
  createEffect(() => props.value, () => {
    const frame = requestAnimationFrame(() => reveal(row.querySelector<HTMLElement>('[aria-checked="true"]') ?? undefined));
    return () => cancelAnimationFrame(frame);
  });
  useInputScope(() => ({ root: row, handle: action => {
    if (action.type !== "move" || (action.direction !== "left" && action.direction !== "right")) return false;
    const buttons = Array.from(row.querySelectorAll("button"));
    const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
    buttons[(index + (action.direction === "left" ? -1 : 1) + buttons.length) % buttons.length]?.focus();
    return true;
  } }));
  return <div class="sk-styles" data-nav-group="">
    <div class="sk-style-heading"><span class="sk-slider-label">{props.label}</span><span>{props.name(focused())}</span></div>
    <div ref={row} class="sk-style-row" role="radiogroup" aria-label={props.label}>
      <For each={props.options}>{(id, index) => <button type="button" role="radio" aria-label={props.name(id)} aria-checked={props.value === id ? "true" : "false"}
        tabindex={focused() === id ? 0 : -1} style={{ "animation-delay": `${index() * 20}ms` }}
        onFocus={event => { setFocus(index()); reveal(event.currentTarget); }} onBlur={() => setFocus(undefined)}
        onClick={() => props.onChange(id)}>
        {props.children(id, index)}
      </button>}</For>
    </div>
  </div>;
}
