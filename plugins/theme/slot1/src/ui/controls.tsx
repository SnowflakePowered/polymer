import { For, Show, createTrackedEffect, createMemo, onSettled, type ParentProps } from "solid-js";
import type { JSX } from "@solidjs/web";
import { useSounds } from "./sounds";
import { dynamic, Portal } from "@solidjs/web";
import { useInputScope, useNavigation, type ActionName, type InputAction } from "@polymer-fe/solid/navigation";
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
  return <Show when={source()}>{src => <span class="sk-glyph" aria-hidden="true" style={{ "mask-image": `url("${src()}")` }} />}</Show>;
}

const ICONS = {
  settings: "M19.14 12.94c.04-.3.06-.61.06-.94 0-.32-.02-.64-.07-.94l2.03-1.58c.18-.14.23-.41.12-.61l-1.92-3.32c-.12-.22-.37-.29-.59-.22l-2.39.96c-.5-.38-1.03-.7-1.62-.94l-.36-2.54c-.04-.24-.24-.41-.48-.41h-3.84c-.24 0-.43.17-.47.41l-.36 2.54c-.59.24-1.13.57-1.62.94l-2.39-.96c-.22-.08-.47 0-.59.22L2.74 8.87c-.12.21-.08.47.12.61l2.03 1.58c-.05.3-.09.63-.09.94s.02.64.07.94l-2.03 1.58c-.18.14-.23.41-.12.61l1.92 3.32c.12.22.37.29.59.22l2.39-.96c.5.38 1.03.7 1.62.94l.36 2.54c.05.24.24.41.48.41h3.84c.24 0 .44-.17.47-.41l.36-2.54c.59-.24 1.13-.56 1.62-.94l2.39.96c.22.08.47 0 .59-.22l1.92-3.32c.12-.22.07-.47-.12-.61l-2.01-1.58zM12 15.6c-1.98 0-3.6-1.62-3.6-3.6s1.62-3.6 3.6-3.6 3.6 1.62 3.6 3.6-1.62 3.6-3.6 3.6z",
  info: "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm1 15h-2v-6h2v6zm0-8h-2V7h2v2z",
  play: "M8 5v14l11-7z",
  account: "M12 12c2.21 0 4-1.79 4-4s-1.79-4-4-4-4 1.79-4 4 1.79 4 4 4zm0 2c-2.67 0-8 1.34-8 4v2h16v-2c0-2.66-5.33-4-8-4z",
  pause: "M6 19h4V5H6v14zm8-14v14h4V5h-4z",
  storage: "M2 20h20v-4H2v4zm2-3h2v2H4v-2zM2 4v4h20V4H2zm4 3H4V5h2v2zm-4 7h20v-4H2v4zm2-3h2v2H4v-2z",
  key: "M12.65 10C11.83 7.67 9.61 6 7 6c-3.31 0-6 2.69-6 6s2.69 6 6 6c2.61 0 4.83-1.67 5.65-4H17v4h4v-4h2v-4H12.65zM7 14c-1.1 0-2-.9-2-2s.9-2 2-2 2 .9 2 2-.9 2-2 2z",
  folder: "M10 4H4c-1.1 0-1.99.9-1.99 2L2 18c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2h-8l-2-2z",
  gamepad: "M21.58 16.09l-1.09-7.66C20.21 6.46 18.52 5 16.53 5H7.47C5.48 5 3.79 6.46 3.51 8.43l-1.09 7.66C2.2 17.63 3.39 19 4.94 19c.68 0 1.32-.27 1.8-.75L9 16h6l2.25 2.25c.48.48 1.13.75 1.8.75 1.56 0 2.75-1.37 2.53-2.91zM11 11H9v2H8v-2H6v-1h2V8h1v2h2v1zm4-1c-.55 0-1-.45-1-1s.45-1 1-1 1 .45 1 1-.45 1-1 1zm2 3c-.55 0-1-.45-1-1s.45-1 1-1 1 .45 1 1-.45 1-1 1z",
  palette: "M12 2C6.49 2 2 6.49 2 12s4.49 10 10 10c1.38 0 2.5-1.12 2.5-2.5 0-.61-.23-1.2-.64-1.67-.08-.1-.13-.21-.13-.33 0-.28.22-.5.5-.5H16c3.31 0 6-2.69 6-6 0-4.96-4.49-9-10-9zm-5.5 11c-.83 0-1.5-.67-1.5-1.5S5.67 10 6.5 10s1.5.67 1.5 1.5S7.33 13 6.5 13zm3-4C8.67 9 8 8.33 8 7.5S8.67 6 9.5 6s1.5.67 1.5 1.5S10.33 9 9.5 9zm5 0c-.83 0-1.5-.67-1.5-1.5S13.67 6 14.5 6s1.5.67 1.5 1.5S15.33 9 14.5 9zm3 4c-.83 0-1.5-.67-1.5-1.5s.67-1.5 1.5-1.5 1.5.67 1.5 1.5-.67 1.5-1.5 1.5z",
  refresh: "M17.65 6.35C16.2 4.9 14.21 4 12 4c-4.42 0-7.99 3.58-7.99 8s3.57 8 7.99 8c3.73 0 6.84-2.55 7.73-6h-2.08c-.82 2.33-3.04 4-5.65 4-3.31 0-6-2.69-6-6s2.69-6 6-6c1.66 0 3.14.69 4.22 1.78L13 11h7V4l-2.35 2.35z",
  delete: "M6 19c0 1.1.9 2 2 2h8c1.1 0 2-.9 2-2V7H6v12zM19 4h-3.5l-1-1h-5l-1 1H5v2h14V4z",
  save: "M17 3H5c-1.11 0-2 .9-2 2v14c0 1.1.89 2 2 2h14c1.1 0 2-.9 2-2V7l-4-4zm-5 16c-1.66 0-3-1.34-3-3s1.34-3 3-3 3 1.34 3 3-1.34 3-3 3zm3-10H5V5h10v4z",
  volume: "M3 9v6h4l5 5V4L7 9H3zm13.5 3c0-1.77-1.02-3.29-2.5-4.03v8.05c1.48-.73 2.5-2.25 2.5-4.02zM14 3.23v2.06c2.89.86 5 3.54 5 6.71s-2.11 5.85-5 6.71v2.06c4.01-.91 7-4.49 7-8.77s-2.99-7.86-7-8.77z",
  extension: "M20.5 11H19V7c0-1.1-.9-2-2-2h-4V3.5C13 2.12 11.88 1 10.5 1S8 2.12 8 3.5V5H4c-1.1 0-1.99.9-1.99 2v3.8H3.5c1.49 0 2.7 1.21 2.7 2.7s-1.21 2.7-2.7 2.7H2V20c0 1.1.9 2 2 2h3.8v-1.5c0-1.49 1.21-2.7 2.7-2.7 1.49 0 2.7 1.21 2.7 2.7V22H17c1.1 0 2-.9 2-2v-4h1.5c1.38 0 2.5-1.12 2.5-2.5S21.88 11 20.5 11z",
  library: "M4 8h4V4H4v4zm6 12h4v-4h-4v4zm-6 0h4v-4H4v4zm0-6h4v-4H4v4zm6 0h4v-4h-4v4zm6-10v4h4V4h-4zm-6 4h4V4h-4v4zm6 6h4v-4h-4v4zm0 6h4v-4h-4v4z",
  search: "M15.5 14h-.79l-.28-.27C15.41 12.59 16 11.11 16 9.5 16 5.91 13.09 3 9.5 3S3 5.91 3 9.5 5.91 16 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14z",
  left: "M15.41 7.41L14 6l-6 6 6 6 1.41-1.41L10.83 12z",
  right: "M10 6L8.59 7.41 13.17 12l-4.58 4.59L10 18l6-6z",
  restore: "M12 3a9 9 0 0 0-8 5L1 5v8h8l-3-3a7 7 0 1 1 1.3 7L6 18.4A9 9 0 1 0 12 3zm-1 4v6l5 3 1-1.7-4-2.4V7z",
  star: "M12 1.5l3.25 6.7 7.4 1.04-5.4 5.16 1.32 7.3L12 18.2l-6.57 3.5 1.32-7.3-5.4-5.16 7.4-1.04z",
  eye: "M12 5C6.7 5 2.6 8.5 1 12c1.6 3.5 5.7 7 11 7s9.4-3.5 11-7c-1.6-3.5-5.7-7-11-7zm0 12a5 5 0 1 1 0-10 5 5 0 0 1 0 10zm0-2a3 3 0 1 1 0-6 3 3 0 0 1 0 6z",
  hide: "M3 2 2 3l3.1 3.2A14 14 0 0 0 1 12c2 4 6 7 11 7 1.85 0 3.54-.41 5.04-1.1L21 22l1-1L3 2zm4.2 6.3L9 10.1a3.5 3.5 0 0 0 4.9 4.9l1.8 1.8A6 6 0 0 1 7.2 8.3zM12 5c5 0 9 3 11 7-.7 1.5-1.75 2.86-3.02 3.96l-2.27-2.27A6 6 0 0 0 10.3 6.3L9.2 5.2C10 5.06 11 5 12 5z",
};
export type IconName = keyof typeof ICONS;

export function Icon(props: { name: IconName; color?: string }) {
  return <svg class="sk-icon" viewBox="0 0 24 24" aria-hidden="true"><path d={ICONS[props.name]} fill={props.color ?? "currentColor"} /></svg>;
}

export type Tone = "gray" | "white" | "red" | "green" | "cyan" | "yellow" | "black";

/** A SLOT-1 action button: a glyph for the input that triggers it, then its label. */
export function ActionButton(props: { action?: ActionName; icon?: IconName; tone?: Tone; label: string; tooltip?: boolean; focusable?: boolean; class?: string; "data-autofocus"?: boolean; onClick(): void }) {
  const sounds = useSounds();
  return <button type="button" class={["sk-button", props.class]} data-tone={props.tone ?? "gray"} tabindex={props.focusable ? 0 : -1} data-autofocus={props["data-autofocus"] || undefined}
    aria-label={props.tooltip ? props.label : undefined} onMouseDown={event => { if (!props.focusable) event.preventDefault(); }} onClick={() => { sounds.play("click"); props.onClick(); }}>
    <Show when={props.action}>{action => <Glyph action={action()} />}</Show>
    <Show when={props.icon}>{icon => <Icon name={icon()} />}</Show>
    <span role={props.tooltip ? "tooltip" : undefined}>{props.label}</span>
  </button>;
}

export function Page(props: ParentProps<{ class?: string; focusWhen?: () => unknown; repeatDelay?: (count: number) => number; onAction?: (action: InputAction) => boolean }>) {
  let root!: HTMLElement;
  const navigation = useNavigation();
  useInputScope(() => ({
    root, navigation: true,
    controller: props.repeatDelay && { repeatRoot: () => root, repeatDelay: props.repeatDelay, dominantAxisThreshold: 12000 },
    handle: action => props.onAction?.(action) ?? false,
  }));
  const overlay = createMemo(() => navigation.hasOverlay());
  createTrackedEffect(() => {
    props.focusWhen?.();
    if (overlay()) return;
    requestAnimationFrame(() => {
      if (root.isConnected && !navigation.overlayOpen() && !root.contains(document.activeElement)) (root.querySelector<HTMLElement>("[data-autofocus]") ?? navigation.items(root)[0])?.focus();
    });
  });
  return <main ref={root} class={["sk-page", props.class]}>{props.children}</main>;
}

export function Dialog(props: ParentProps<{ open: boolean; title: string; class?: string; buttons?: JSX.Element; onClose(): void; onAction?: (action: InputAction) => boolean }>) {
  return <Show when={props.open}><Portal><DialogBody {...props} /></Portal></Show>;
}

function DialogBody(props: ParentProps<{ title: string; class?: string; buttons?: JSX.Element; onClose(): void; onAction?: (action: InputAction) => boolean }>) {
  let root!: HTMLElement;
  const sounds = useSounds();
  onSettled(() => sounds.play("open"));
  useInputScope(() => ({ root, overlay: true, navigation: true, initialFocus: () => root.querySelector<HTMLElement>("[data-autofocus]"), handle: action => {
    if (props.onAction?.(action)) return true;
    if (action.type !== "back") return false;
    props.onClose();
    return true;
  } }));
  return <div class="sk-scrim"><section ref={root} class={["sk-dialog", props.class]} role="dialog" aria-label={props.title}>
    <h2 class="sk-dialog-title">{props.title}</h2>
    <div class="sk-dialog-body">{props.children}</div>
    <Show when={props.buttons}><div class="sk-dialog-buttons">{props.buttons}</div></Show>
  </section></div>;
}

export function Row(props: ParentProps<{ label: string; caption?: string; icon?: IconName; image?: string | null; onActivate?: () => void; disabled?: boolean }>) {
  let root!: HTMLElement;
  useInputScope(() => ({ root, handle: action => {
    if (action.type !== "move" || action.direction !== "right" || !props.onActivate || props.disabled) return false;
    props.onActivate(); return true;
  } }));
  const RowElement = dynamic(() => props.onActivate ? "button" : "div");
  return <RowElement ref={(element: HTMLElement) => { root = element; }} type={props.onActivate ? "button" : undefined} class="sk-row" disabled={props.onActivate ? props.disabled : undefined} onClick={() => props.onActivate?.()}>
    <Show when={props.image} fallback={<Show when={props.icon}>{icon => <Icon name={icon()} />}</Show>}>{image => <img class="sk-row-banner" src={image()} alt="" />}</Show>
    <div class="sk-row-text"><Show when={props.caption}><small>{props.caption}</small></Show><span>{props.label}</span></div>
    <div class="sk-row-actions">{props.children}<Show when={props.onActivate}><svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="m9 5 7 7-7 7" /></svg></Show></div>
  </RowElement>;
}

/** Cycles through options with the d-pad or a click, like the option strips in the Socket app it's modelled on. */
/** A grid of color swatches, outlining the chosen one. */
export function Swatches(props: { label: string; value: string | undefined; colors: Readonly<Record<string, string>>; onChange(color: string): void }) {
  return <div class="sk-swatches" role="radiogroup" aria-label={props.label}>
    <For each={Object.entries(props.colors)}>{([name, color]) => <button type="button" class="sk-swatch" role="radio" aria-label={name} aria-checked={props.value === name ? "true" : "false"}
      style={{ background: color }} onClick={() => props.onChange(name)} />}</For>
  </div>;
}

const TICKS = 25, TICK_SPACING = 1.1;

/** A value nudged a step at a time along a tick ruler, like the sliders in Socket. */
export function Slider(props: { label: string; value: number; min: number; max: number; step: number; onChange(value: number): void }) {
  const sounds = useSounds();
  const step = (direction: number) => {
    const next = Math.round(Math.min(props.max, Math.max(props.min, props.value + direction * props.step)) / props.step) * props.step;
    if (next === props.value) return;
    sounds.play("scroll");
    props.onChange(Number(next.toFixed(2)));
  };
  const ticks = createMemo(() => {
    const shift = (Math.round(props.value / props.step) % 4) / 4;
    return Array.from({ length: TICKS }, (_, index) => {
      const offset = index - (TICKS - 1) / 2 - shift;
      const fade = Math.round(100 * Math.max(0, 1 - Math.abs(offset) / ((TICKS - 1) / 2)));
      return { left: `calc(50% + ${(offset * TICK_SPACING).toFixed(3)}rem)`, background: `color-mix(in srgb, var(${Math.abs(offset) < 3 ? "--sk-ink" : "--sk-muted"}) ${fade}%, var(--sk-chip))` };
    });
  });
  let root!: HTMLDivElement;
  useInputScope(() => ({ root, handle: action => {
    if (action.type !== "move" || (action.direction !== "left" && action.direction !== "right")) return false;
    step(action.direction === "left" ? -1 : 1);
    return true;
  } }));
  return <div class="sk-slider-field">
    <small class="sk-slider-label">{props.label}</small>
    <div ref={root} class="sk-slider" tabindex={0}>
      <button type="button" tabindex={-1} class="sk-slider-step" onClick={() => step(-1)}><Icon name="left" /></button>
      <div class="sk-ruler">
        <For each={ticks()}>{tick => <><i class="sk-tick" style={{ left: tick.left, background: tick.background, top: "0.15rem" }} /><i class="sk-tick" style={{ left: tick.left, background: tick.background, bottom: "0.15rem" }} /></>}</For>
        <span class="sk-ruler-value">{props.value.toFixed(2)}</span>
      </div>
      <button type="button" tabindex={-1} class="sk-slider-step" onClick={() => step(1)}><Icon name="right" /></button>
    </div>
  </div>;
}

export function OptionStrip<T extends string>(props: { label: string; value: T; options: readonly { value: T; label: string }[]; onChange(value: T): void }) {
  const index = () => Math.max(0, props.options.findIndex(option => option.value === props.value));
  const sounds = useSounds();
  const step = (direction: number) => {
    const count = props.options.length;
    if (count < 2) return;
    sounds.play("scroll");
    props.onChange(props.options[(index() + direction + count) % count].value);
  };
  let root!: HTMLButtonElement;
  useInputScope(() => ({ root, handle: action => {
    if (action.type !== "move" || (action.direction !== "left" && action.direction !== "right")) return false;
    step(action.direction === "left" ? -1 : 1);
    return true;
  } }));
  return <button ref={root} type="button" class="sk-strip" onClick={() => step(1)}>
    <small>{props.label}</small>
    <span class="sk-strip-value"><Icon name="left" /><span>{props.options[index()]?.label ?? "None"}</span><Icon name="right" /></span>
  </button>;
}
