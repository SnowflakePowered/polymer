import { For, Show, createEffect, createSignal, onSettled } from "solid-js";
import type { JSX } from "@solidjs/web";
import { Portal } from "@solidjs/web";
import { useInputScope, useNavigation, type InputAction } from "@polymer-fe/solid/navigation";
import { useShell } from "../app/shell";
import { Glide } from "../home/motion";
import { CornerButton } from "./controls";
import { TouchScroll } from "./scroll";
import { useSounds } from "./sounds";

export type Detail = { id: string; title: string; barred?: boolean; content(props: DetailProps): JSX.Element };
/** What a page can do in its stack. A `barred` page has a bar of its own in place of the back button. */
export type DetailProps = { onOpen(detail: Detail): void; onClose(): void; onLeave(leave: () => void): void; Bar(props: { children: JSX.Element }): JSX.Element };

const TURN_MS = 500;
const FADE_MS = 400;
const GHOST = 0.15;
const TITLE_SHIFT = 12;
const settle = (time: number) => 1 - (1 - time) ** 4;

/** A page on its way through the stack: a wall on the right before it is opened, flat while shown, and a wall on the left once another page covers it. */
class Layer {
  readonly turn: Glide;
  readonly fade: Glide;
  focused: HTMLElement | null = null;
  leave: (() => void) | undefined;
  root!: HTMLDivElement;
  bar!: HTMLDivElement;

  constructor(readonly page: Detail, depth: number) {
    this.turn = new Glide(depth);
    this.fade = new Glide(depth < 0 ? 0 : Layer.alpha(depth));
  }

  private static alpha(depth: number) { return depth === 0 ? 1 : depth === 1 ? GHOST : 0; }

  sink(depth: number, finished?: () => void) {
    if (this.turn.goal === depth) return;
    this.turn.run(depth, TURN_MS, undefined, settle);
    this.fade.run(Layer.alpha(depth), FADE_MS, finished);
  }

  readonly transform = () => {
    const depth = this.turn.value(), wall = Math.min(1, Math.abs(depth));
    if (!depth) return "none";
    if (depth < 0) return `translate3d(${(100 * wall).toFixed(3)}%, 0, ${(20.625 * wall).toFixed(4)}rem) rotateY(${(-90 * wall).toFixed(3)}deg)`;
    return `translateX(${(-50 * wall).toFixed(3)}%) translate3d(${(-7.25 * wall).toFixed(4)}rem, 0, ${(-9.375 * wall).toFixed(4)}rem) rotateY(${(90 * wall + 16.2 * Math.max(0, depth - 1)).toFixed(3)}deg)`;
  };

  readonly title = (): JSX.CSSProperties => {
    const depth = this.turn.value(), shown = depth > 0 ? Math.max(0, 1 - depth) : this.fade.value();
    return { opacity: shown.toFixed(3), transform: `translateX(${((depth > 0 ? shown - 1 : 1 - shown) * TITLE_SHIFT).toFixed(3)}rem)` };
  };
}

/** The pages opened on top of each other, first to last. */
export class Pages {
  private readonly state;
  readonly layers;

  constructor(first: Detail, ...opened: Detail[]) {
    const pages = [first, ...opened];
    this.state = createSignal<readonly Layer[]>(pages.map((page, index) => new Layer(page, pages.length - 1 - index)));
    this.layers = this.state[0];
  }

  private readonly closing = createSignal<readonly Layer[]>([]);

  readonly shown = () => [...this.layers(), ...this.closing[0]()];
  readonly current = () => this.layers().at(-1)!;

  open(page: Detail) {
    this.current().focused = document.activeElement as HTMLElement | null;
    this.show([...this.layers(), new Layer(page, -1)]);
  }

  /** Goes back a page, or answers false on the first. */
  back() {
    const layer = this.current();
    if (this.layers().length < 2) return false;
    layer.leave?.();
    this.closing[1](layers => [...layers, layer]);
    this.show(this.layers().slice(0, -1));
    layer.sink(-1, () => {
      layer.turn.stop();
      this.closing[1](layers => layers.filter(other => other !== layer));
    });
    return true;
  }

  private show(layers: readonly Layer[]) {
    this.state[1](layers);
    layers.forEach((layer, index) => layer.sink(layers.length - 1 - index));
  }
}

/** Shows the last of `pages` with the one before it turned away behind it. The back button follows the last item of a page. */
export function PageStack(props: { pages: Pages; corner: boolean; onBack(): void }) {
  let root!: HTMLDivElement, view!: HTMLDivElement, corner: HTMLButtonElement | undefined;
  const shell = useShell(), sounds = useSounds(), navigation = useNavigation();
  const current = () => props.pages.current();
  const focus = () => {
    const layer = current(), items = navigation.items(layer.root);
    const target = items.find(item => item === layer.focused) ?? items.find(item => item.hasAttribute("data-autofocus")) ?? items[0];
    if (target) target.focus({ preventScroll: target === layer.focused });
    else (document.activeElement as HTMLElement | null)?.blur();
  };
  let scroll: TouchScroll | undefined;
  onSettled(() => { scroll = new TouchScroll(view, shell.home.unit, () => current().root.firstElementChild as HTMLElement); });
  createEffect(current, () => { scroll?.halt(); requestAnimationFrame(focus); });
  const reach = (item: HTMLElement | undefined) => {
    item?.focus();
    item?.scrollIntoView({ block: "nearest" });
    return true;
  };
  const listed = () => navigation.items(current().root).filter(item => !current().bar.contains(item));
  const descend = (active: Element) => {
    const items = listed(), bottom = active.getBoundingClientRect().bottom - 1;
    if (current().page.barred) return reach(items[items.indexOf(active as HTMLElement) + 1] ?? navigation.items(current().bar)[0]);
    return !!corner?.isConnected && !items.some(item => item.getBoundingClientRect().top >= bottom) && reach(corner);
  };
  const along = (active: Element, direction?: string) => {
    const items = navigation.items(current().bar), step = direction === "left" ? -1 : direction === "right" ? 1 : 0;
    if (direction === "up") return reach(listed().at(-1));
    return step ? reach(items[items.indexOf(active as HTMLElement) + step]) : true;
  };
  const move = (action: InputAction) => {
    const active = document.activeElement;
    if (action.type !== "move" || !active) return false;
    if (active === corner) return action.direction === "up" ? reach(listed().at(-1)) : true;
    if (current().bar.contains(active)) return along(active, action.direction);
    return action.direction === "down" && current().root.contains(active) && descend(active);
  };
  useInputScope(() => ({ root, handle: move }));
  const use = (layer: Layer): DetailProps => ({
    onOpen: page => { sounds.play("decide"); props.pages.open(page); },
    onClose: props.onBack,
    onLeave: leave => { layer.leave = leave; },
    Bar: bar => <Portal mount={layer.bar}>{bar.children}</Portal>,
  });
  return <div ref={root} class="ob-stack">
    <div class="ob-settings-title"><For each={props.pages.shown()}>{layer => <h1 style={layer.title()}>{layer.page.title}</h1>}</For></div>
    <div ref={view} class="ob-settings-view">
      <For each={props.pages.shown()}>{layer => <div class="ob-layer" aria-hidden={layer === current() ? undefined : "true"} style={{ opacity: layer.fade.value().toFixed(3) }}>
        <div ref={layer.root} class="ob-layer-page" style={{ transform: layer.transform() }}>
          <div class="ob-settings-list">{layer.page.content(use(layer))}</div>
          <div ref={layer.bar} class="ob-bar" />
        </div>
      </div>}</For>
    </div>
    <Show when={(props.corner || props.pages.layers().length > 1) && !current().page.barred}><CornerButton ref={button => { corner = button; }} focusable onClick={props.onBack} /></Show>
  </div>;
}
