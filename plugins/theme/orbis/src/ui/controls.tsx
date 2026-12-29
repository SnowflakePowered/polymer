import { For, Show, createTrackedEffect, createMemo, createSignal, createUniqueId, onSettled, type ParentProps } from "solid-js";
import { Motion } from "solid-motion";
import type { JSX } from "@solidjs/web";
import { useSounds } from "./sounds";
import { useShell } from "../app/shell";
import { Busy } from "./busy";
import { TouchScroll } from "./scroll";
import { Portal } from "@solidjs/web";
import { useInputScope, useNavigation, type ActionName, type InputAction, type ScopeOptions } from "@polymer-fe/solid/navigation";
import button_a from "@polymer-fe/controller-assets/prompts/pads/xbox_button_a.svg";
import button_b from "@polymer-fe/controller-assets/prompts/pads/xbox_button_b.svg";
import button_x from "@polymer-fe/controller-assets/prompts/pads/xbox_button_x.svg";
import button_y from "@polymer-fe/controller-assets/prompts/pads/xbox_button_y.svg";
import button_lb from "@polymer-fe/controller-assets/prompts/pads/xbox_lb.svg";
import button_rb from "@polymer-fe/controller-assets/prompts/pads/xbox_rb.svg";
import button_menu from "@polymer-fe/controller-assets/prompts/pads/xbox_button_menu.svg";
import key_enter from "@polymer-fe/controller-assets/prompts/keyboard/enter.svg";
import key_escape from "@polymer-fe/controller-assets/prompts/keyboard/escape.svg";
import key_shift from "@polymer-fe/controller-assets/prompts/keyboard/shift.svg";
import key_page_up from "@polymer-fe/controller-assets/prompts/keyboard/page-up.svg";
import key_page_down from "@polymer-fe/controller-assets/prompts/keyboard/page-down.svg";

const PADS: Partial<Record<ActionName, string>> = { activate: button_a, back: button_b, details: button_x, option: button_y, previous: button_lb, next: button_rb, confirm: button_menu, pause: button_menu };
const KEYS: Partial<Record<ActionName, string>> = { activate: key_enter, back: key_escape, details: key_shift, previous: key_page_up, next: key_page_down };

export function Glyph(props: { action: ActionName }) {
  const navigation = useNavigation();
  const source = () => (navigation.origin() === "controller" ? PADS : KEYS)[props.action];
  return <Show when={source()}>{src => <img class="ob-glyph" src={src()} alt="" />}</Show>;
}

const ICONS = {
  globe: "M12 1a11 11 0 1 0 0 22 11 11 0 1 0 0-22ZM4 8h3q.5-2.5 2-4.5A9 9 0 0 0 4 8Zm5 0h6c-1.4-6.5-4.6-6.5-6 0Zm8 0h3a9 9 0 0 0-5-4.5Q16.5 5.5 17 8ZM3.3 10a9 9 0 0 0 0 4H7a22 22 0 0 1 0-4ZM9 10a22 22 0 0 0 0 4h6a22 22 0 0 0 0-4Zm8 0a22 22 0 0 1 0 4h3.7a9 9 0 0 0 0-4ZM4 16a9 9 0 0 0 5 4.5Q7.5 18.5 7 16Zm5 0c1.4 6.5 4.6 6.5 6 0Zm8 0q-.5 2.5-2 4.5a9 9 0 0 0 5-4.5Z",
  wifi: "M6 4a13 13 0 0 1 13 13h-2A11 11 0 0 0 6 6Zm0 4a9 9 0 0 1 9 9h-2a7 7 0 0 0-7-7Zm0 4a5 5 0 0 1 5 5H9a3 3 0 0 0-3-3Zm-2.5 3.5H8V20H3.5Z",
  bluetooth: "M12 2C6 2 5 6 5 12s1 10 7 10 7-4 7-10S18 2 12 2Zm-.7 1.5 5 5-3.5 3.5 3.5 3.5-5 5v-7l-2.6 2.6-1.1-1.1 3-3-3-3 1.1-1.1 2.6 2.6Zm1.4 3.6v3.2l1.6-1.6Zm0 6.6v3.2l1.6-1.6Z",
  screen: "M5 4h14q4 0 4 4v8q0 4-4 4H5q-4 0-4-4V8q0-4 4-4Zm0 2Q3 6 3 8v8q0 2 2 2h14q2 0 2-2V8q0-2-2-2Z",
  sun: "M11 0h2v4h-2Zm0 20h2v4h-2ZM0 11h4v2H0Zm20 0h4v2h-4ZM3 4.4 4.4 3l3 3L6 7.4Zm13.6 13.6 1.4-1.4 3 3-1.4 1.4ZM3 19.6l3-3L7.4 18l-3 3ZM16.6 6l3-3L21 4.4l-3 3ZM12 6a6 6 0 1 0 0 12 6 6 0 1 0 0-12Zm0 2a4 4 0 1 1 0 8 4 4 0 1 1 0-8Z",
  settings: "M19.14 12.94c.04-.3.06-.61.06-.94 0-.32-.02-.64-.07-.94l2.03-1.58c.18-.14.23-.41.12-.61l-1.92-3.32c-.12-.22-.37-.29-.59-.22l-2.39.96c-.5-.38-1.03-.7-1.62-.94l-.36-2.54c-.04-.24-.24-.41-.48-.41h-3.84c-.24 0-.43.17-.47.41l-.36 2.54c-.59.24-1.13.57-1.62.94l-2.39-.96c-.22-.08-.47 0-.59.22L2.74 8.87c-.12.21-.08.47.12.61l2.03 1.58c-.05.3-.09.63-.09.94s.02.64.07.94l-2.03 1.58c-.18.14-.23.41-.12.61l1.92 3.32c.12.22.37.29.59.22l2.39-.96c.5.38 1.03.7 1.62.94l.36 2.54c.05.24.24.41.48.41h3.84c.24 0 .44-.17.47-.41l.36-2.54c.59-.24 1.13-.56 1.62-.94l2.39.96c.22.08.47 0 .59-.22l1.92-3.32c.12-.22.07-.47-.12-.61l-2.01-1.58zM12 15.6c-1.98 0-3.6-1.62-3.6-3.6s1.62-3.6 3.6-3.6 3.6 1.62 3.6 3.6-1.62 3.6-3.6 3.6z",
  info: "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm1 15h-2v-6h2v6zm0-8h-2V7h2v2z",
  play: "M8 5v14l11-7z",
  account: "M12 12c2.21 0 4-1.79 4-4s-1.79-4-4-4-4 1.79-4 4 1.79 4 4 4zm0 2c-2.67 0-8 1.34-8 4v2h16v-2c0-2.66-5.33-4-8-4z",
  pause: "M6 19h4V5H6v14zm8-14v14h4V5h-4z",
  storage: "M2 20h20v-4H2v4zm2-3h2v2H4v-2zM2 4v4h20V4H2zm4 3H4V5h2v2zm-4 7h20v-4H2v4zm2-3h2v2H4v-2z",
  folder: "M10 4H4c-1.1 0-1.99.9-1.99 2L2 18c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2h-8l-2-2z",
  gamepad: "M21.58 16.09l-1.09-7.66C20.21 6.46 18.52 5 16.53 5H7.47C5.48 5 3.79 6.46 3.51 8.43l-1.09 7.66C2.2 17.63 3.39 19 4.94 19c.68 0 1.32-.27 1.8-.75L9 16h6l2.25 2.25c.48.48 1.13.75 1.8.75 1.56 0 2.75-1.37 2.53-2.91zM11 11H9v2H8v-2H6v-1h2V8h1v2h2v1zm4-1c-.55 0-1-.45-1-1s.45-1 1-1 1 .45 1 1-.45 1-1 1zm2 3c-.55 0-1-.45-1-1s.45-1 1-1 1 .45 1 1-.45 1-1 1z",
  palette: "M12 2C6.49 2 2 6.49 2 12s4.49 10 10 10c1.38 0 2.5-1.12 2.5-2.5 0-.61-.23-1.2-.64-1.67-.08-.1-.13-.21-.13-.33 0-.28.22-.5.5-.5H16c3.31 0 6-2.69 6-6 0-4.96-4.49-9-10-9zm-5.5 11c-.83 0-1.5-.67-1.5-1.5S5.67 10 6.5 10s1.5.67 1.5 1.5S7.33 13 6.5 13zm3-4C8.67 9 8 8.33 8 7.5S8.67 6 9.5 6s1.5.67 1.5 1.5S10.33 9 9.5 9zm5 0c-.83 0-1.5-.67-1.5-1.5S13.67 6 14.5 6s1.5.67 1.5 1.5S15.33 9 14.5 9zm3 4c-.83 0-1.5-.67-1.5-1.5s.67-1.5 1.5-1.5 1.5.67 1.5 1.5-.67 1.5-1.5 1.5z",
  refresh: "M17.65 6.35C16.2 4.9 14.21 4 12 4c-4.42 0-7.99 3.58-7.99 8s3.57 8 7.99 8c3.73 0 6.84-2.55 7.73-6h-2.08c-.82 2.33-3.04 4-5.65 4-3.31 0-6-2.69-6-6s2.69-6 6-6c1.66 0 3.14.69 4.22 1.78L13 11h7V4l-2.35 2.35z",
  delete: "M6 19c0 1.1.9 2 2 2h8c1.1 0 2-.9 2-2V7H6v12zM19 4h-3.5l-1-1h-5l-1 1H5v2h14V4z",
  save: "M17 3H5c-1.11 0-2 .9-2 2v14c0 1.1.89 2 2 2h14c1.1 0 2-.9 2-2V7l-4-4zm-5 16c-1.66 0-3-1.34-3-3s1.34-3 3-3 3 1.34 3 3-1.34 3-3 3zm3-10H5V5h10v4z",
  volume: "M3 9v6h4l5 5V4L7 9H3zm13.5 3c0-1.77-1.02-3.29-2.5-4.03v8.05c1.48-.73 2.5-2.25 2.5-4.02zM14 3.23v2.06c2.89.86 5 3.54 5 6.71s-2.11 5.85-5 6.71v2.06c4.01-.91 7-4.49 7-8.77s-2.99-7.86-7-8.77z",
  extension: "M20.5 11H19V7c0-1.1-.9-2-2-2h-4V3.5C13 2.12 11.88 1 10.5 1S8 2.12 8 3.5V5H4c-1.1 0-1.99.9-1.99 2v3.8H3.5c1.49 0 2.7 1.21 2.7 2.7s-1.21 2.7-2.7 2.7H2V20c0 1.1.9 2 2 2h3.8v-1.5c0-1.49 1.21-2.7 2.7-2.7 1.49 0 2.7 1.21 2.7 2.7V22H17c1.1 0 2-.9 2-2v-4h1.5c1.38 0 2.5-1.12 2.5-2.5S21.88 11 20.5 11z",
  quiet: "M5 9v6h4l5 5V4L9 9H5z",
  power: "M13 3h-2v10h2V3zm4.83 2.17l-1.42 1.42C17.99 7.86 19 9.81 19 12c0 3.87-3.13 7-7 7s-7-3.13-7-7c0-2.19 1.01-4.14 2.58-5.42L6.17 5.17C4.23 6.82 3 9.26 3 12c0 4.97 4.03 9 9 9s9-4.03 9-9c0-2.74-1.23-5.18-3.17-6.83z",
  disc: "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm0 14.5c-2.49 0-4.5-2.01-4.5-4.5S9.51 7.5 12 7.5s4.5 2.01 4.5 4.5-2.01 4.5-4.5 4.5zm0-5.5c-.55 0-1 .45-1 1s.45 1 1 1 1-.45 1-1-.45-1-1-1z",
  check: "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z",
  close: "M19 6.41L17.59 5 12 10.59 6.41 5 5 6.41 10.59 12 5 17.59 6.41 19 12 13.41 17.59 19 19 17.59 13.41 12z",
  library: "M4 8h4V4H4v4zm6 12h4v-4h-4v4zm-6 0h4v-4H4v4zm0-6h4v-4H4v4zm6 0h4v-4h-4v4zm6-10v4h4V4h-4zm-6 4h4V4h-4v4zm6 6h4v-4h-4v4zm0 6h4v-4h-4v4z",
  search: "M15.5 14h-.79l-.28-.27C15.41 12.59 16 11.11 16 9.5 16 5.91 13.09 3 9.5 3S3 5.91 3 9.5 5.91 16 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14z",
};
export type IconName = keyof typeof ICONS;

export function Icon(props: { name: IconName; color?: string }) {
  return <svg class="ob-icon" viewBox="0 0 24 24" aria-hidden="true"><path d={ICONS[props.name]} fill={props.color ?? "currentColor"} fill-rule={props.name === "globe" || props.name === "bluetooth" ? "evenodd" : "nonzero"} /></svg>;
}

/** The fading triangle at the end of a row which leads somewhere. */
export function Arrow() {
  const id = createUniqueId();
  return <svg class="ob-arrow" viewBox="0 0 46 46" aria-hidden="true">
    <defs><linearGradient id={id} gradientUnits="userSpaceOnUse" x1="22" y1="0" x2="36" y2="0"><stop offset="0" stop-color="#e4e4e4" stop-opacity="0" /><stop offset="1" stop-color="#e4e4e4" stop-opacity="0.75" /></linearGradient></defs>
    <path d="M23 10 45 23 23 36Z" fill={`url(#${id})`} />
  </svg>;
}

const TURN_FADE = [[12, 0.94], [16.5, 0.88], [24.5, 0.71], [32.5, 0.45], [40.5, 0.17], [46, 0]] as const;
const TURN_SHADOW = Array.from({ length: 15 }, (_, spread) => {
  const x = (value: number) => (value - 0.505 * spread).toFixed(2);
  const y = (value: number, side: number) => (value + side * 0.863 * spread).toFixed(2);
  const arc = `A${spread} ${spread} 0 0 1`;
  return {
    opacity: 0.0538 * (1 - spread / 22),
    path: `M${x(21.9)} ${y(33, -1)}L${x(42)} ${y(21.2, -1)}${arc} ${42 + spread} 21.2V44.8${arc} ${x(42)} ${y(44.8, 1)}L${x(21.9)} ${y(33, 1)}${arc} ${x(21.9)} ${y(33, -1)}Z`,
  };
});

/** The triangle at the edge of the screen which turns to the page beside it. */
export function TurnButton(props: { side: "left" | "right"; label: string; onClick(): void }) {
  const id = createUniqueId();
  return <button type="button" class={`ob-turn ob-turn-${props.side}`} tabindex={-1} aria-label={props.label} onClick={props.onClick}>
    <svg viewBox="0 0 60 60" aria-hidden="true">
      <defs>
        <linearGradient id={id} gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="60" y2="0"><For each={TURN_FADE}>{([x, opacity]) => <stop offset={x / 60} stop-color="#ffffff" stop-opacity={opacity} />}</For></linearGradient>
        <For each={TURN_SHADOW}>{(layer, index) => <linearGradient id={`${id}-${index()}`} gradientUnits="userSpaceOnUse" x1="12" y1="0" x2="48" y2="0"><stop offset="0" stop-color="#000000" stop-opacity={layer.opacity} /><stop offset="1" stop-color="#000000" stop-opacity="0" /></linearGradient>}</For>
      </defs>
      <g transform={props.side === "right" ? "translate(60 0) scale(-1 1)" : undefined}>
        <For each={TURN_SHADOW}>{(layer, index) => <path d={layer.path} fill={`url(#${id}-${index()})`} />}</For>
        <path d="M12 30 47 9.5V50.5Z" fill={`url(#${id})`} />
      </g>
    </svg>
  </button>;
}

export function CloseButton(props: { onClick(): void }) {
  return <button type="button" class="ob-quick-close" tabindex={-1} aria-label="Close" onClick={props.onClick}><Icon name="close" /></button>;
}

/** The glass disc in the bottom left corner which goes back. */
export function CornerButton(props: { ref?(button: HTMLButtonElement): void; focusable?: boolean; onClick(): void }) {
  const sounds = useSounds();
  return <button type="button" ref={props.ref} class="ob-back" tabindex={props.focusable ? 0 : -1} aria-label="Back" onMouseDown={event => event.preventDefault()} onClick={() => { sounds.play("cancel"); props.onClick(); }}>
    <svg viewBox="0 0 64 64"><g transform="translate(2 3)"><path d="M15 31 28.4 17.8V44z" fill="#000000" fill-opacity="0.3" /><path d="M27 30.8H40.5a8.5 8.5 0 0 1 0 17H40" fill="none" stroke="#000000" stroke-opacity="0.3" stroke-width="6" stroke-linecap="round" /></g><path d="M15 31 28.4 17.8V44z" fill="currentColor" /><path d="M27 30.8H40.5a8.5 8.5 0 0 1 0 17H40" fill="none" stroke="currentColor" stroke-width="6" stroke-linecap="round" /></svg><i />
  </button>;
}

export type Tone = "gray" | "white" | "red" | "green" | "cyan" | "yellow" | "black";

/** A Orbis action button: a glyph for the input that triggers it, then its label. */
export function ActionButton(props: { action?: ActionName; icon?: IconName; tone?: Tone; label: string; focusable?: boolean; class?: string; "data-autofocus"?: boolean; onClick(): void }) {
  const sounds = useSounds();
  return <button type="button" class={["ob-button", props.class]} data-tone={props.tone ?? "gray"} tabindex={props.focusable ? 0 : -1} data-autofocus={props["data-autofocus"] || undefined}
    onMouseDown={event => { if (!props.focusable) event.preventDefault(); }} onClick={() => { sounds.play(props.action === "back" ? "cancel" : "decide"); props.onClick(); }}>
    <Show when={props.action}>{action => <Glyph action={action()} />}</Show>
    <Show when={props.icon}>{icon => <Icon name={icon()} />}</Show>
    <span>{props.label}</span>
  </button>;
}

export function Page(props: ParentProps<{ class?: string; focusWhen?: () => unknown; controller?: ScopeOptions["controller"]; onAction?: (action: InputAction) => boolean }>) {
  let root!: HTMLElement;
  const navigation = useNavigation();
  useInputScope(() => ({ root, navigation: true, controller: props.controller, handle: action => props.onAction?.(action) ?? false }));
  const overlay = createMemo(() => navigation.hasOverlay());
  createTrackedEffect(() => {
    props.focusWhen?.();
    if (overlay()) return;
    requestAnimationFrame(() => {
      if (root.isConnected && !navigation.overlayOpen() && !root.contains(document.activeElement)) {
        const items = navigation.items(root);
        (items.find(item => item.hasAttribute("data-autofocus")) ?? items[0])?.focus();
      }
    });
  });
  return <main ref={root} class={["ob-page", props.class]}>{props.children}</main>;
}

type DialogProps = ParentProps<{ title: string; icon?: string; class?: string; side?: boolean; buttons?: JSX.Element; onClose(): void; onAction?: (action: InputAction) => boolean }>;

export function Dialog(props: DialogProps & { open: boolean }) {
  return <Show when={props.open}><Portal><DialogBody {...props} /></Portal></Show>;
}

function DialogBody(props: DialogProps) {
  let root!: HTMLElement;
  const common = !props.side && !props.class?.includes("ob-quick") && props.class !== "ob-wallpapers";
  const sounds = useSounds();
  const home = useShell().home;
  onSettled(() => {
    sounds.play("dialog");
    const { frames, duration } = props.side
      ? { frames: { transform: ["translateX(100%)", "translateX(0%)"] }, duration: 220 }
      : root.classList.contains("ob-wallpapers")
      ? { frames: { opacity: [0, 1], transform: ["translateY(14rem)", "translateY(0rem)"] }, duration: 280 }
      : root.classList.contains("ob-quick")
      ? { frames: { opacity: [0, 1] }, duration: 160 }
      : { frames: { opacity: [0, 1], transform: ["scale(0.94)", "scale(1)"] }, duration: 180 };
    const animation = root.animate(frames, { duration, easing: "ease-out" });
    new TouchScroll(root, home.unit, () => root.querySelector<HTMLElement>(".ob-dialog-body")!, false);
    return () => animation.cancel();
  });
  useInputScope(() => ({ root, overlay: true, navigation: true, initialFocus: () => root.querySelector<HTMLElement>("[data-autofocus]"), handle: action => {
    if (props.onAction?.(action)) return true;
    if (action.type !== "back") return false;
    props.onClose();
    return true;
  } }));
  return <Motion.div initial={props.side ? false : { opacity: 0 }} animate={{ opacity: 1 }} transition={{ duration: 0.16, ease: "easeOut" }} class="ob-scrim" data-side={props.side ? "" : undefined} data-common={common ? "" : undefined} onClick={event => { if (props.side && event.target === event.currentTarget) props.onClose(); }}><section ref={root} class={["ob-dialog", props.class]} role="dialog" aria-label={props.title}>
    <Show when={props.icon}>{src => <img class="ob-dialog-icon" src={src()} alt="" />}</Show>
    <Show when={!props.side}><h2 class="ob-dialog-title">{props.title}</h2></Show>
    <div class="ob-dialog-body">{props.children}</div>
    <Show when={props.buttons}><div class="ob-dialog-buttons">{props.buttons}</div></Show>
    <Show when={common && props.buttons}><div class="ob-dialog-hints" aria-hidden="true"><Glyph action="activate" />Enter<Glyph action="back" />Back</div></Show>
  </section></Motion.div>;
}

export function Row(props: ParentProps<{ label: string; caption?: string; icon?: IconName; image?: string | null; focusable?: boolean; busy?: boolean }>) {
  return <div class="ob-row" tabindex={props.focusable ? 0 : undefined}>
    <Show when={props.image} fallback={<Show when={props.busy} fallback={<Show when={props.icon}>{icon => <Icon name={icon()} />}</Show>}><Busy /></Show>}>{image => <img class="ob-row-banner" src={image()} alt="" />}</Show>
    <div class="ob-row-text"><Show when={props.caption}><small>{props.caption}</small></Show><span>{props.label}</span></div>
    <div class="ob-row-actions">{props.children}</div>
  </div>;
}

/** A row which turns a setting on or off. */
export function CheckRow(props: { label: string; caption?: string; icon: IconName; checked: boolean; onChange(checked: boolean): void }) {
  const sounds = useSounds();
  return <button type="button" class="ob-row" role="checkbox" aria-checked={props.checked ? "true" : "false"} onClick={() => { sounds.play("decide"); props.onChange(!props.checked); }}>
    <Icon name={props.icon} /><span class="ob-row-text"><span>{props.label}</span><Show when={props.caption}><small>{props.caption}</small></Show></span>
    <span class="ob-check"><Show when={props.checked}><svg viewBox="0 0 56 56" aria-hidden="true"><path fill="#ffffff" d={TICK} /></svg></Show></span>
  </button>;
}

/** A row which opens a page of its own. */
export function LinkRow(props: { label: string; caption?: string; value?: string; icon: IconName; onClick(): void }) {
  return <button type="button" class="ob-row" onClick={props.onClick}>
    <Icon name={props.icon} /><span class="ob-row-text"><Show when={props.caption}><small>{props.caption}</small></Show><span>{props.label}</span></span><span>{props.value}</span><Arrow />
  </button>;
}

/** A lime bar in a glass track, with a highlight running along it. */
export function Progress(props: { value: number | null }) {
  const percent = () => props.value === null ? undefined : Math.round(Math.max(0, Math.min(1, props.value)) * 100);
  return <div class="ob-progress" role="progressbar" aria-valuenow={percent()}>
    <Show when={props.value !== null} fallback={<span class="ob-indeterminate"><i /></span>}>
      <span style={{ width: `${percent() ?? 0}%` }}><i /></span>
    </Show>
  </div>;
}

/** A knob on a glass track, moved in tenths by dragging it or with left and right. */
export function Slider(props: { value: number; label: string; onChange(value: number): void }) {
  let root!: HTMLDivElement;
  let dragged: number | null = null;
  const set = (value: number) => props.onChange(Math.max(0, Math.min(1, Math.round(value * 10) / 10)));
  const slide = (event: PointerEvent) => {
    if (event.pointerId !== dragged) return;
    const track = root.getBoundingClientRect();
    set((event.clientX - track.left) / track.width);
  };
  const grab = (event: PointerEvent) => { dragged = event.pointerId; root.setPointerCapture?.(event.pointerId); slide(event); };
  const drop = () => { dragged = null; };
  useInputScope(() => ({ root, handle: action => {
    if (action.type !== "move" || (action.direction !== "left" && action.direction !== "right")) return false;
    set(props.value + (action.direction === "left" ? -0.1 : 0.1));
    return true;
  } }));
  return <div ref={root} class="ob-slider" role="slider" tabindex={0} aria-label={props.label} aria-valuenow={Math.round(props.value * 100)}
    onPointerDown={grab} onPointerMove={slide} onPointerUp={drop} onPointerCancel={drop}><i style={{ left: `${Math.round(props.value * 100)}%` }} /></div>;
}

const TICK = "M17 20L27 30.5Q37 15 52 9V19.5Q37 26 27 40.5L17 28Z";

/** Shows the chosen option; activating it lists the others, and left and right step through them. */
export function OptionStrip<T extends string>(props: { label: string; icon?: IconName; value: T; options: readonly { value: T; label: string }[]; onChange(value: T): void }) {
  const index = () => Math.max(0, props.options.findIndex(option => option.value === props.value));
  const sounds = useSounds();
  const [listing, setListing] = createSignal(false);
  const step = (direction: number) => {
    const count = props.options.length;
    if (count < 2) return;
    sounds.play("move");
    props.onChange(props.options[(index() + direction + count) % count].value);
  };
  let root!: HTMLButtonElement;
  useInputScope(() => ({ root, handle: action => {
    if (action.type !== "move" || (action.direction !== "left" && action.direction !== "right")) return false;
    step(action.direction === "left" ? -1 : 1);
    return true;
  } }));
  return <>
    <button ref={root} type="button" class="ob-strip" onClick={() => { sounds.play("decide"); setListing(props.options.length > 1); }}>
      <Show when={props.icon}>{icon => <Icon name={icon()} />}</Show><span class="ob-strip-label">{props.label}</span><span class="ob-strip-value">{props.options[index()]?.label ?? "None"}</span><Arrow />
    </button>
    <Dialog open={listing()} title={props.label} class="ob-choices" side onClose={() => { setListing(false); root.focus(); }}>
      <For each={props.options}>{(option, position) => <button type="button" class="ob-choice" aria-current={position() === index() ? "true" : undefined} data-autofocus={position() === index() || undefined}
        onClick={() => { sounds.play("decide"); setListing(false); root.focus(); props.onChange(option.value); }}>
        <svg class="ob-tick" viewBox="0 0 56 56" aria-hidden="true"><Show when={position() === index()}><path fill="#000000" fill-opacity="0.45" d={TICK} transform="translate(2 4)" /><path fill="#f4f7fa" d={TICK} /></Show></svg><span>{option.label}</span>
      </button>}</For>
    </Dialog>
  </>;
}
