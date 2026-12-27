import { For, Show, createEffect, createSignal, onSettled } from "solid-js";
import type { JSX } from "@solidjs/web";
import { useInputScope, useNavigation } from "@polymer-fe/solid/navigation";
import { useShell } from "../app/shell";
import { CornerButton } from "./controls";
import { TouchScroll } from "./scroll";
import { useSounds } from "./sounds";

const SHOWN = 100;

/** A field over the list of what matches it. `idle` heads the list while nothing is typed. */
export function SearchPanel<T>(props: { placeholder: string; text: string; onText(text: string): void; results: readonly T[]; idle: string; empty: string; full?: boolean; onClose(): void; children(item: T): JSX.Element }) {
  let root!: HTMLElement, list!: HTMLDivElement, field!: HTMLInputElement;
  const shell = useShell(), sounds = useSounds(), navigation = useNavigation();
  const [shown, setShown] = createSignal(SHOWN);
  const count = () => !props.text.trim() ? props.idle : props.results.length === 1 ? "1 result" : `${props.results.length} results`;
  createEffect(() => props.text, () => { setShown(SHOWN); });
  const more = () => { if (list.scrollTop + list.clientHeight * 2 > list.scrollHeight) setShown(rows => Math.min(rows + SHOWN, Math.max(SHOWN, props.results.length))); };
  const type = () => navigation.fields.open(field);
  onSettled(() => void requestAnimationFrame(() => { field.focus(); type(); }));
  sounds.play("dialog");
  let scroll: TouchScroll | undefined;
  onSettled(() => { scroll = new TouchScroll(list.parentElement!, shell.home.unit); });
  createEffect(() => props.results, () => scroll?.halt());
  useInputScope(() => ({ root, overlay: true, navigation: true, handle: action => {
    if (action.type === "back") props.onClose();
    else if (action.type === "details") type();
    else return false;
    return true;
  } }));
  return <section ref={root} class="ob-search" data-full={props.full ? "" : undefined} role="dialog" aria-label={props.placeholder}>
    <header class="ob-search-bar">
      <input ref={field} type="search" class="ob-well ob-well-text" aria-label={props.placeholder} placeholder={props.placeholder} value={props.text} onInput={event => props.onText(event.currentTarget.value)} />
      <span class="ob-search-count">{count()}</span>
    </header>
    <div class="ob-search-view"><div ref={list} class="ob-search-list" onScroll={more}>
      <For each={props.results.slice(0, shown())} fallback={<Show when={props.text.trim()}><p>{props.empty}</p></Show>}>{props.children}</For>
    </div></div>
    <CornerButton onClick={props.onClose} />
  </section>;
}
