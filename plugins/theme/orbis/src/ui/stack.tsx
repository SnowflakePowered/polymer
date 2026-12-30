import { For, Show, createEffect, createMemo, createSignal, onSettled } from "solid-js";
import type { JSX } from "@solidjs/web";
import { Portal } from "@solidjs/web";
import { useInputScope, useNavigation, type InputAction } from "@polymer-fe/solid/navigation";
import { useShell } from "../app/shell";
import { Motion, Presence } from "solid-motion";
import { CornerButton, Page } from "./controls";
import { TouchScroll } from "./scroll";
import { useSounds } from "./sounds";

export type Detail = { id: string; title: string; barred?: boolean; content(props: DetailProps): JSX.Element };
/** What a page can do in its stack. A `barred` page has a bar of its own in place of the back button. */
export type DetailProps = { onOpen(detail: Detail): void; onClose(): void; onLeave(leave: () => void): void; Bar(props: { children: JSX.Element }): JSX.Element };

const TURN = { duration: 0.5, ease: (time: number) => 1 - (1 - time) ** 4 };
const FADE = { duration: 0.4, ease: "linear" } as const;
const ENTER = { transform: "translateX(100%) translate3d(0rem, 0, 20.625rem) rotateY(-90deg)" };
const FRONT = { transform: "translateX(0%) translate3d(0rem, 0, 0rem) rotateY(0deg)" };
const TITLE = { opacity: 0, transform: "translateX(12rem)" };

class Layer {
  focused: HTMLElement | null = null;
  leave: (() => void) | undefined;
  root!: HTMLDivElement;
  bar!: HTMLDivElement;

  constructor(readonly page: Detail, readonly entering = false) {}

  static pose(depth: number) {
    if (!depth) return { turn: FRONT, opacity: 1 };
    const angle = 90 + 16.2 * (depth - 1);
    return { turn: { transform: `translateX(-50%) translate3d(-7.25rem, 0, -9.375rem) rotateY(${angle}deg)` }, opacity: depth === 1 ? 0.15 : 0 };
  }
}

/** The pages opened on top of each other, first to last. */
export class Pages {
  private readonly state;
  readonly layers;

  constructor(first: Detail, ...opened: Detail[]) {
    const pages = [first, ...opened];
    this.state = createSignal<readonly Layer[]>(pages.map(page => new Layer(page)));
    this.layers = this.state[0];
  }

  readonly current = () => this.layers().at(-1)!;

  open(page: Detail) {
    this.current().focused = document.activeElement as HTMLElement | null;
    this.state[1]([...this.layers(), new Layer(page, true)]);
  }

  /** Goes back a page, or answers false on the first. */
  back() {
    const layer = this.current();
    if (this.layers().length < 2) return false;
    layer.leave?.();
    layer.root.parentElement?.setAttribute("aria-hidden", "true");
    this.state[1](this.layers().slice(0, -1));
    return true;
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
    <div class="ob-settings-title"><Presence><For each={props.pages.layers()}>{layer =>
      <Motion.h1 initial={layer.entering ? TITLE : false} animate={layer === current() ? { opacity: 1, transform: "translateX(0rem)" } : { opacity: 0, transform: "translateX(-12rem)" }}
        transition={layer === current() ? FADE : TURN} exit={{ ...TITLE, transition: FADE }}>{layer.page.title}</Motion.h1>
    }</For></Presence></div>
    <div ref={view} class="ob-settings-view">
      <Presence><For each={props.pages.layers()}>{(layer, index) => {
        const pose = createMemo(() => Layer.pose(props.pages.layers().length - 1 - index()));
        return <Motion.div data-projected="" class="ob-layer" aria-hidden={layer === current() ? undefined : "true"}
          initial={layer.entering ? { opacity: 0 } : false} animate={{ opacity: pose().opacity }} exit={{ opacity: 0 }} transition={FADE}>
          <Motion.div ref={element => { layer.root = element; }} class="ob-layer-page" data-projected=""
            initial={layer.entering ? ENTER : false} animate={pose().turn} transition={TURN} exit={ENTER}>
            <div class="ob-settings-list">{layer.page.content(use(layer))}</div>
            <div ref={layer.bar} class="ob-bar" />
          </Motion.div>
        </Motion.div>;
      }}</For></Presence>
    </div>
    <Show when={(props.corner || props.pages.layers().length > 1) && !current().page.barred}><CornerButton ref={button => { corner = button; }} focusable onClick={props.onBack} /></Show>
  </div>;
}

export function StackPage(props: { pages: Pages; children?: JSX.Element; class?: string }) {
  const shell = useShell(), pages = props.pages;
  const back = () => { if (!pages.back()) shell.navigate("/", true); };
  return <Page class={props.class ?? "ob-settings"} controller={{
    repeatRoot: () => pages.current().root,
    repeatDelay: count => count === 0 ? 300 : count < 10 ? 80 : 40,
    dominantAxisThreshold: 79 * 256,
  }} onAction={action => {
    if (action.type === "back") back();
    return action.type === "back";
  }}>
    {props.children}
    <PageStack pages={pages} corner onBack={back} />
  </Page>;
}
