import { For, Show, omit, type ParentProps } from "solid-js";
import { type JSX } from "@solidjs/web";
import { useFocusRing, useInputScope, useNavigation, type ActionHint, type InputAction } from "./input";
import { ButtonGlyph, KeyGlyph, type KeyName } from "./media";

export function Screen(props: ParentProps<{ class?: string; hints?: readonly ActionHint[]; onAction?: (action: InputAction) => boolean }>) {
  let root!: HTMLElement;
  useInputScope(() => ({ root, navigation: true, hints: () => props.hints ?? [], handle: action => props.onAction?.(action) ?? false }));
  return <main ref={root} class={["hz-screen", props.class]}>{props.children}<Show when={props.hints?.length}><ActionHints /></Show></main>;
}
export function ScreenHeader(props: ParentProps<{ title: string; description?: string; icon?: JSX.Element }>) {
  return <header class="hz-screen-header">{props.icon}<div><h1>{props.title}</h1><Show when={props.description}><p>{props.description}</p></Show></div>{props.children}</header>;
}
export function NavigationRail(props: JSX.HTMLAttributes<HTMLElement>) {
  const rest = omit(props, "class");
  return <aside {...rest} class={["hz-navigation-rail", props.class]} />;
}
export function MasterDetail(props: ParentProps<{ navigation: JSX.Element; detail?: JSX.Element }>) {
  return <div class="hz-master-detail" data-detail={props.detail ? "" : undefined}><aside class="hz-master-pane">{props.navigation}</aside><section class="hz-content-pane">{props.children}</section><Show when={props.detail}><aside class="hz-detail-pane">{props.detail}</aside></Show></div>;
}
export function Section(props: ParentProps<{ title: string; description?: string }>) {
  return <section class="hz-section"><h2>{props.title}</h2><Show when={props.description}><p class="hz-description">{props.description}</p></Show>{props.children}</section>;
}
export function SettingRow(props: ParentProps<{ description?: string }>) {
  let row!: HTMLDivElement;
  useFocusRing(() => row, () => {
    const active = document.activeElement;
    if (active?.closest(".hz-slider, .hz-button")) return null;
    return active?.closest(".hz-textbox") ?? row;
  });
  return <div ref={row} class="hz-setting-row" data-nav-group onClick={event => {
    if (!row.contains(event.target) || event.target.closest("button, input, label, a, .hz-slider")) return;
    const control = row.querySelector<HTMLElement>(".hz-choice-trigger, input[type=checkbox]");
    if (!control || control.hasAttribute("disabled")) return;
    control.focus();
    control.click();
  }}>
    {props.children}<Show when={props.description}><p class="hz-description">{props.description}</p></Show>
  </div>;
}
export function DetailList(props: { items: readonly { label: string; value: JSX.Element }[] }) {
  return <dl class="hz-details"><For each={props.items}>{item => <div><dt>{item.label}</dt><dd>{item.value}</dd></div>}</For></dl>;
}
export function Divider() { return <hr class="hz-divider" />; }
const keys = { move: "arrows", activate: "enter", back: "escape", details: "shift", option: "shift", confirm: "enter", pause: "escape", previous: "page-up", next: "page-down" } as const;
const glyphs = { move: "dpad", activate: "a", back: "b", details: "x", option: "y", confirm: "plus", pause: "home", previous: "l", next: "r" } as const;
export function ActionHints(props: { hints?: readonly ActionHint[] }) {
  const navigation = useNavigation();
  const hints = () => props.hints ?? navigation.hints();
  return <footer class="hz-hints"><For keyed={false} each={hints()}>{hint => <span><Show when={navigation.origin() === "controller"} fallback={<KeyGlyph name={(hint().keyboard ?? keys[hint().action]) as KeyName} />}><ButtonGlyph button={glyphs[hint().action]} /></Show>{hint().label}</span>}</For></footer>;
}
