import { For, Show, createContext, createTrackedEffect, createMemo, createSignal, onCleanup, useContext, type ParentProps } from "solid-js";
import type { JSX } from "@solidjs/web";
import { dynamic, insert, Portal } from "@solidjs/web";
import { windowCaption } from "@polymer-fe/frontend/platform";
import { useInputScope, useNavigation, type ActionName, type InputAction } from "./input";
import button_a from "@polymer-fe/controller-assets/prompts/pads/xbox_button_a.svg";
import button_b from "@polymer-fe/controller-assets/prompts/pads/xbox_button_b.svg";
import button_x from "@polymer-fe/controller-assets/prompts/pads/xbox_button_x.svg";
import button_y from "@polymer-fe/controller-assets/prompts/pads/xbox_button_y.svg";
import button_menu from "@polymer-fe/controller-assets/prompts/pads/xbox_button_menu.svg";
import key_enter from "@polymer-fe/controller-assets/prompts/keyboard/enter.svg";
import key_escape from "@polymer-fe/controller-assets/prompts/keyboard/escape.svg";
import key_shift from "@polymer-fe/controller-assets/prompts/keyboard/shift.svg";

export const OverlayMount = createContext<HTMLElement>();

export function OverlayPortal(props: ParentProps) {
  const mount = useContext(OverlayMount);
  if (!mount) return <Portal>{props.children}</Portal>;
  const layer = mount.appendChild(mount.ownerDocument.createElement("div"));
  onCleanup(() => layer.remove());
  insert(layer, () => props.children);
  return null;
}

const PADS: Partial<Record<ActionName, string>> = { activate: button_a, back: button_b, details: button_x, option: button_y, confirm: button_menu, pause: button_menu };
const KEYS: Partial<Record<ActionName, string>> = { activate: key_enter, back: key_escape, details: key_shift };

export function Glyph(props: { action: ActionName }) {
  const navigation = useNavigation();
  const source = () => (navigation.origin() === "controller" ? PADS : KEYS)[props.action];
  return <Show when={source()}>{src => <img class="gl-glyph" src={src()} alt="" />}</Show>;
}

const ICONS = {
  grid: "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z",
  list: "M4 6h2v2H4zm4 0h12v2H8zM4 11h2v2H4zm4 0h12v2H8zM4 16h2v2H4zm4 0h12v2H8z",
  search: "M15.5 14h-.79l-.28-.27A6.47 6.47 0 0 0 16 9.5 6.5 6.5 0 1 0 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14z",
  settings: "M19.14 12.94c.04-.3.06-.61.06-.94 0-.32-.02-.64-.07-.94l2.03-1.58c.18-.14.23-.41.12-.61l-1.92-3.32c-.12-.22-.37-.29-.59-.22l-2.39.96c-.5-.38-1.03-.7-1.62-.94l-.36-2.54c-.04-.24-.24-.41-.48-.41h-3.84c-.24 0-.43.17-.47.41l-.36 2.54c-.59.24-1.13.57-1.62.94l-2.39-.96c-.22-.08-.47 0-.59.22L2.74 8.87c-.12.21-.08.47.12.61l2.03 1.58c-.05.3-.09.63-.09.94s.02.64.07.94l-2.03 1.58c-.18.14-.23.41-.12.61l1.92 3.32c.12.22.37.29.59.22l2.39-.96c.5.38 1.03.7 1.62.94l.36 2.54c.05.24.24.41.48.41h3.84c.24 0 .44-.17.47-.41l.36-2.54c.59-.24 1.13-.56 1.62-.94l2.39.96c.22.08.47 0 .59-.22l1.92-3.32c.12-.22.07-.47-.12-.61l-2.01-1.58zM12 15.6c-1.98 0-3.6-1.62-3.6-3.6s1.62-3.6 3.6-3.6 3.6 1.62 3.6 3.6-1.62 3.6-3.6 3.6z",
  star: "M22 9.24l-7.19-.62L12 2 9.19 8.63 2 9.24l5.46 4.73L5.82 21 12 17.27 18.18 21l-1.63-7.03L22 9.24zM12 15.4l-3.76 2.27 1-4.28-3.32-2.88 4.38-.38L12 6.1l1.71 4.04 4.38.38-3.32 2.88 1 4.28L12 15.4z",
  starred: "M12 17.27L18.18 21l-1.64-7.03L22 9.24l-7.19-.61L12 2 9.19 8.63 2 9.24l5.46 4.73L5.82 21z",
  clock: "M11.99 2C6.47 2 2 6.48 2 12s4.47 10 9.99 10C17.52 22 22 17.52 22 12S17.52 2 11.99 2zM12 20c-4.42 0-8-3.58-8-8s3.58-8 8-8 8 3.58 8 8-3.58 8-8 8zm.5-13H11v6l5.25 3.15.75-1.23-4.5-2.67z",
  games: "M4 6H2v14c0 1.1.9 2 2 2h14v-2H4V6zm16-4H8c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h12c1.1 0 2-.9 2-2V4c0-1.1-.9-2-2-2zm0 14H8V4h12v12z",
  play: "M8 5v14l11-7z",
  pause: "M6 19h4V5H6v14zm8-14v14h4V5h-4z",
  power: "M13 3h-2v10h2V3zm4.83 2.17l-1.42 1.42C17.99 7.86 19 9.81 19 12c0 3.87-3.13 7-7 7s-7-3.13-7-7c0-2.19 1.01-4.14 2.58-5.42L6.17 5.17C4.23 6.82 3 9.26 3 12c0 4.97 4.03 9 9 9s9-4.03 9-9c0-2.74-1.23-5.18-3.17-6.83z",
  save: "M17 3H5c-1.11 0-2 .9-2 2v14c0 1.1.89 2 2 2h14c1.1 0 2-.9 2-2V7l-4-4zm-5 16c-1.66 0-3-1.34-3-3s1.34-3 3-3 3 1.34 3 3-1.34 3-3 3zm3-10H5V5h10v4z",
  quieter: "M18.5 12c0-1.77-1.02-3.29-2.5-4.03v8.05c1.48-.73 2.5-2.25 2.5-4.02zM5 9v6h4l5 5V4L9 9H5z",
  louder: "M3 9v6h4l5 5V4L7 9H3zm13.5 3c0-1.77-1.02-3.29-2.5-4.03v8.05c1.48-.73 2.5-2.25 2.5-4.02zM14 3.23v2.06c2.89.86 5 3.54 5 6.71s-2.11 5.85-5 6.71v2.06c4.01-.91 7-4.49 7-8.77s-2.99-7.86-7-8.77z",
  disc: "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm0 14.5c-2.49 0-4.5-2.01-4.5-4.5S9.51 7.5 12 7.5s4.5 2.01 4.5 4.5-2.01 4.5-4.5 4.5zm0-5.5c-.55 0-1 .45-1 1s.45 1 1 1 1-.45 1-1-.45-1-1-1z",
  close: "M19 6.41L17.59 5 12 10.59 6.41 5 5 6.41 10.59 12 5 17.59 6.41 19 12 13.41 17.59 19 19 17.59 13.41 12z",
  minus: "M19 13H5v-2h14v2z",
  plus: "M19 13h-6v6h-2v-6H5v-2h6V5h2v6h6v2z",
  folder: "M10 4H4c-1.1 0-1.99.9-1.99 2L2 18c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2h-8l-2-2z",
  gamepad: "M21.58 16.09l-1.09-7.66C20.21 6.46 18.52 5 16.53 5H7.47C5.48 5 3.79 6.46 3.51 8.43l-1.09 7.66C2.2 17.63 3.39 19 4.94 19c.68 0 1.32-.27 1.8-.75L9 16h6l2.25 2.25c.48.48 1.13.75 1.8.75 1.56 0 2.75-1.37 2.53-2.91zM11 11H9v2H8v-2H6v-1h2V8h1v2h2v1zm4-1c-.55 0-1-.45-1-1s.45-1 1-1 1 .45 1 1-.45 1-1 1zm2 3c-.55 0-1-.45-1-1s.45-1 1-1 1 .45 1 1-.45 1-1 1z",
  palette: "M12 2C6.49 2 2 6.49 2 12s4.49 10 10 10c1.38 0 2.5-1.12 2.5-2.5 0-.61-.23-1.2-.64-1.67-.08-.1-.13-.21-.13-.33 0-.28.22-.5.5-.5H16c3.31 0 6-2.69 6-6 0-4.96-4.49-9-10-9zm-5.5 11c-.83 0-1.5-.67-1.5-1.5S5.67 10 6.5 10s1.5.67 1.5 1.5S7.33 13 6.5 13zm3-4C8.67 9 8 8.33 8 7.5S8.67 6 9.5 6s1.5.67 1.5 1.5S10.33 9 9.5 9zm5 0c-.83 0-1.5-.67-1.5-1.5S13.67 6 14.5 6s1.5.67 1.5 1.5S15.33 9 14.5 9zm3 4c-.83 0-1.5-.67-1.5-1.5s.67-1.5 1.5-1.5 1.5.67 1.5 1.5-.67 1.5-1.5 1.5z",
  refresh: "M17.65 6.35C16.2 4.9 14.21 4 12 4c-4.42 0-7.99 3.58-7.99 8s3.57 8 7.99 8c3.73 0 6.84-2.55 7.73-6h-2.08c-.82 2.33-3.04 4-5.65 4-3.31 0-6-2.69-6-6s2.69-6 6-6c1.66 0 3.14.69 4.22 1.78L13 11h7V4l-2.35 2.35z",
  delete: "M6 19c0 1.1.9 2 2 2h8c1.1 0 2-.9 2-2V7H6v12zM19 4h-3.5l-1-1h-5l-1 1H5v2h14V4z",
  extension: "M20.5 11H19V7c0-1.1-.9-2-2-2h-4V3.5C13 2.12 11.88 1 10.5 1S8 2.12 8 3.5V5H4c-1.1 0-1.99.9-1.99 2v3.8H3.5c1.49 0 2.7 1.21 2.7 2.7s-1.21 2.7-2.7 2.7H2V20c0 1.1.9 2 2 2h3.8v-1.5c0-1.49 1.21-2.7 2.7-2.7 1.49 0 2.7 1.21 2.7 2.7V22H17c1.1 0 2-.9 2-2v-4h1.5c1.38 0 2.5-1.12 2.5-2.5S21.88 11 20.5 11z",
  left: "M15.41 7.41L14 6l-6 6 6 6 1.41-1.41L10.83 12z",
  right: "M10 6L8.59 7.41 13.17 12l-4.58 4.59L10 18l6-6z",
  storage: "M2 20h20v-4H2v4zm2-3h2v2H4v-2zM2 4v4h20V4H2zm4 3H4V5h2v2zm-4 7h20v-4H2v4zm2-3h2v2H4v-2z",
  key: "M12.65 10C11.83 7.67 9.61 6 7 6c-3.31 0-6 2.69-6 6s2.69 6 6 6c2.61 0 4.83-1.67 5.65-4H17v4h4v-4h2v-4H12.65zM7 14c-1.1 0-2-.9-2-2s.9-2 2-2 2 .9 2 2-.9 2-2 2z",
  display: "M21 3H3c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h5v2h8v-2h5c1.1 0 1.99-.9 1.99-2L23 5c0-1.1-.9-2-2-2zm0 14H3V5h18v12z",
  updown: "M12 4l5 5H7zm0 16l-5-5h10z",
  check: "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z",
  sync: "M12 4V1L8 5l4 4V6c3.31 0 6 2.69 6 6 0 1.01-.25 1.97-.7 2.8l1.46 1.46C19.54 15.03 20 13.57 20 12c0-4.42-3.58-8-8-8zm0 14c-3.31 0-6-2.69-6-6 0-1.01.25-1.97.7-2.8L5.24 7.74C4.46 8.97 4 10.43 4 12c0 4.42 3.58 8 8 8v3l4-4-4-4v3z",
  tile: "M6 4h12a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z",
  keyboard: "M20 5H4c-1.1 0-1.99.9-1.99 2L2 17c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V7c0-1.1-.9-2-2-2zm-9 3h2v2h-2V8zm0 3h2v2h-2v-2zM8 8h2v2H8V8zm0 3h2v2H8v-2zm-1 2H5v-2h2v2zm0-3H5V8h2v2zm9 7H8v-2h8v2zm0-4h-2v-2h2v2zm0-3h-2V8h2v2zm3 3h-2v-2h2v2zm0-3h-2V8h2v2z",
};
export type IconName = keyof typeof ICONS;
export const SYMBOLS: Partial<Record<IconName, string>> = {
  grid: "square.grid.2x2", list: "list.bullet", search: "magnifyingglass", settings: "gearshape", star: "star", starred: "star.fill",
  clock: "clock", games: "rectangle.stack", play: "play.fill", pause: "pause.fill", power: "power",
  quieter: "speaker.wave.1.fill", louder: "speaker.wave.3.fill", disc: "opticaldisc", close: "xmark", minus: "minus", plus: "plus",
  folder: "folder", gamepad: "gamecontroller", palette: "paintpalette", refresh: "arrow.clockwise", delete: "trash", key: "key.fill",
  extension: "puzzlepiece.extension", left: "chevron.left", right: "chevron.right", display: "display",
  updown: "chevron.up.chevron.down", check: "checkmark", keyboard: "keyboard", tile: "square.fill", sync: "arrow.triangle.2.circlepath",
};
export const INK = "#f5f5f7";
export const ACCENT = "#0091ff";

export function Icon(props: { name: IconName; color?: string; class?: string }) {
  if (MACOS && SYMBOLS[props.name]) return <img class={["gl-icon", props.class]} alt="" aria-hidden="true" src={`symbol:${SYMBOLS[props.name]}?color=${encodeURIComponent(props.color ?? INK)}`} />;
  return <svg class={["gl-icon", props.class]} viewBox="0 0 24 24" aria-hidden="true"><path d={ICONS[props.name]} fill={props.color ?? INK} /></svg>;
}

export const MACOS = window.Polymer.sys.osIdentifier.startsWith("macos-");

export type Tone = "plain" | "prominent" | "destructive" | "bare";

export function Glass(props: { variant?: "regular" | "clear"; tone?: Tone }) {
  return <liquid-glass class="gl-glass" data-variant={props.variant ?? "regular"} data-tone={props.tone} />;
}

export function ControlGlass(props: { tone?: Tone }) {
  return <Show when={MACOS && props.tone !== "bare"}><Glass tone={props.tone} /></Show>;
}

export const controlGlass = (tone?: Tone) => MACOS && tone !== "bare" || undefined;

export function Button(props: { icon?: IconName; iconColor?: string; label?: string; action?: ActionName; tone?: Tone; class?: string; title?: string; pressed?: boolean; disabled?: boolean; "data-autofocus"?: boolean; onClick(): void }) {
  return <button type="button" class={["gl-button", props.class]} data-tone={props.tone ?? "plain"} title={props.title ?? props.label} aria-pressed={props.pressed ? "true" : "false"} disabled={props.disabled}
    data-autofocus={props["data-autofocus"] || undefined} data-icon-only={!props.label || undefined} data-glass={controlGlass(props.tone)} onClick={() => props.onClick()}>
    <ControlGlass tone={props.tone} />
    <Show when={props.action}>{action => <Glyph action={action()} />}</Show>
    <Show when={props.icon}>{icon => <Icon name={icon()} color={props.iconColor} />}</Show>
    <Show when={props.label}><span>{props.label}</span></Show>
  </button>;
}

export function Page(props: ParentProps<{ class?: string; focusWhen?: () => unknown; onAction?: (action: InputAction) => boolean }>) {
  let root!: HTMLElement;
  const navigation = useNavigation();
  useInputScope(() => ({ root, navigation: true, handle: action => props.onAction?.(action) ?? false }));
  const overlay = createMemo(() => navigation.hasOverlay());
  createTrackedEffect(() => {
    props.focusWhen?.();
    if (overlay()) return;
    requestAnimationFrame(() => {
      if (root.isConnected && !navigation.overlayOpen() && !root.contains(document.activeElement)) (root.querySelector<HTMLElement>("[data-autofocus]") ?? navigation.items(root)[0])?.focus();
    });
  });
  return <main ref={root} class={["gl-page", props.class]}>{props.children}</main>;
}

export function Sheet(props: ParentProps<{ open: boolean; title: string; class?: string; buttons?: JSX.Element; onClose(): void; onAction?: (action: InputAction) => boolean }>) {
  return <Show when={props.open}><OverlayPortal><SheetBody {...props} /></OverlayPortal></Show>;
}

function SheetBody(props: ParentProps<{ title: string; class?: string; buttons?: JSX.Element; onClose(): void; onAction?: (action: InputAction) => boolean }>) {
  let root!: HTMLElement;
  useInputScope(() => ({ root, overlay: true, navigation: true, initialFocus: () => root.querySelector<HTMLElement>("[data-autofocus]"), handle: action => {
    if (props.onAction?.(action)) return true;
    if (action.type !== "back") return false;
    props.onClose();
    return true;
  } }));
  return <div class="gl-scrim" onClick={event => { if (event.target === event.currentTarget) props.onClose(); }}>
    <section ref={root} class={["gl-sheet gl-surface", props.class]} role="dialog" aria-label={props.title}>
      <Glass />
      <h2 class="gl-sheet-title">{props.title}</h2>
      <div class="gl-sheet-body">{props.children}</div>
      <Show when={props.buttons}><div class="gl-sheet-buttons">{props.buttons}</div></Show>
    </section>
  </div>;
}

export type AlertAction = { label: string; role?: "default" | "cancel" | "destructive"; autofocus?: boolean; onClick(): void };

export function Alert(props: { open: boolean; title: string; message?: string; actions: readonly AlertAction[]; onClose(): void }) {
  return <Sheet open={props.open} title={props.title} class="gl-alert" onClose={props.onClose} buttons={<For each={props.actions}>{action =>
    <button type="button" class="gl-alert-button" data-role={action.role ?? "default"} data-autofocus={action.autofocus || undefined} onClick={() => action.onClick()}>{action.label}</button>
  }</For>}>
    <Show when={props.message}><p class="gl-alert-message">{props.message}</p></Show>
  </Sheet>;
}

export function Row(props: ParentProps<{ label: string; caption?: string; icon?: IconName; image?: string; onActivate?: () => void; disabled?: boolean }>) {
  let root!: HTMLElement;
  useInputScope(() => ({ root, handle: action => {
    if (action.type !== "move" || action.direction !== "right" || !props.onActivate || props.disabled) return false;
    props.onActivate(); return true;
  } }));
  const RowElement = dynamic(() => props.onActivate ? "button" : "div");
  return <RowElement ref={(element: HTMLElement) => { root = element; }} type={props.onActivate ? "button" : undefined} class="gl-row" disabled={props.onActivate ? props.disabled : undefined} onClick={() => props.onActivate?.()}>
    <Show when={props.image} fallback={<Show when={props.icon}>{icon => <Icon name={icon()} />}</Show>}>{src => <img class="gl-row-image" src={src()} alt="" />}</Show>
    <div class="gl-row-text"><span>{props.label}</span><Show when={props.caption}><small>{props.caption}</small></Show></div>
    <div class="gl-row-actions">{props.children}<Show when={props.onActivate}><svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="m9 5 7 7-7 7" /></svg></Show></div>
  </RowElement>;
}

export function Picker<T extends string>(props: { label: string; value: T; options: readonly { value: T; label: string }[]; onChange(value: T): void }) {
  const index = () => Math.max(0, props.options.findIndex(option => option.value === props.value));
  const step = (direction: number) => {
    const count = props.options.length;
    if (count > 1) props.onChange(props.options[(index() + direction + count) % count].value);
  };
  let root!: HTMLButtonElement;
  useInputScope(() => ({ root, handle: action => {
    if (action.type !== "move" || (action.direction !== "left" && action.direction !== "right")) return false;
    step(action.direction === "left" ? -1 : 1);
    return true;
  } }));
  return <div class="gl-row">
    <div class="gl-row-text"><span>{props.label}</span></div>
    <button ref={root} type="button" class="gl-picker" data-glass={controlGlass()} onClick={() => step(1)}>
      <ControlGlass />
      <Icon name="left" /><span>{props.options[index()]?.label ?? "None"}</span><Icon name="right" />
    </button>
  </div>;
}

export function Slider(props: { label: string; value: number; min: number; max: number; step?: number; format?: (value: number) => string; onChange(value: number): void }) {
  let root!: HTMLDivElement, rail!: HTMLDivElement;
  const [dragging, setDragging] = createSignal<number | null>(null);
  const value = () => dragging() ?? props.value;
  const step = () => props.step ?? 1;
  const clamp = (next: number) => Math.min(props.max, Math.max(props.min, props.min + Math.round((next - props.min) / step()) * step()));
  const fraction = () => props.max > props.min ? (value() - props.min) / (props.max - props.min) : 0;
  const at = (x: number) => { const rect = rail.getBoundingClientRect(); return clamp(props.min + (x - rect.left) / Math.max(1, rect.width) * (props.max - props.min)); };
  const commit = (next: number) => { if (next !== props.value) props.onChange(next); };
  useInputScope(() => ({ root, handle: action => {
    if (action.type !== "move" || (action.direction !== "left" && action.direction !== "right")) return false;
    commit(clamp(value() + (action.direction === "left" ? -step() : step())));
    return true;
  } }));
  const press = (event: MouseEvent) => {
    if (event.button !== 0) return;
    event.preventDefault();
    const owner = root.ownerDocument;
    const move = (moved: MouseEvent) => { const next = at(moved.clientX); setDragging(next); commit(next); };
    const release = () => {
      owner.removeEventListener("mousemove", move, true);
      owner.removeEventListener("mouseup", release, true);
      setDragging(null);
    };
    owner.addEventListener("mousemove", move, true);
    owner.addEventListener("mouseup", release, true);
    move(event);
  };
  return <div ref={root} class="gl-slider" role="slider" tabindex={0} aria-label={props.label} aria-valuemin={props.min} aria-valuemax={props.max} aria-valuenow={value()}
    data-dragging={dragging() !== null || undefined} onMouseDown={MACOS ? undefined : press}>
    <div ref={rail} class="gl-slider-rail" data-native-widget={MACOS ? "slider" : undefined} aria-valuemin={props.min} aria-valuemax={props.max} aria-valuenow={value()}
      onChange={(event: Event) => commit(clamp(Number((event as InputEvent).data)))}>
      <div class="gl-slider-track"><div class="gl-slider-fill" style={{ width: `${fraction() * 100}%` }} /></div>
      <span class="gl-slider-knob" style={{ left: `${fraction() * 100}%` }}><ControlGlass /></span>
    </div>
    <Show when={props.format}>{format => <span class="gl-slider-value">{format()(value())}</span>}</Show>
  </div>;
}

export function Toggle(props: { label: string; checked: boolean; onChange(checked: boolean): void }) {
  return <button type="button" class="gl-switch" role="switch" aria-label={props.label} aria-checked={props.checked ? "true" : "false"} data-native-widget={MACOS ? "switch" : undefined}
    onClick={(event: MouseEvent) => { if (!MACOS || !event.detail) props.onChange(!props.checked); }} onChange={(event: Event) => props.onChange((event as InputEvent).data === "1")}>
    <span class="gl-switch-knob"><ControlGlass /></span>
  </button>;
}

export type DropdownOption<T extends string> = { value: T; label: string; icon?: string };

export function Dropdown<T extends string>(props: { label: string; value: T; options: readonly DropdownOption<T>[]; glass?: boolean; onChange(value: T): void }) {
  const current = () => props.options.find(option => option.value === props.value);
  const glass = () => props.glass === false ? "bare" : undefined;
  if (MACOS) return <div class="gl-dropdown">
    <div class="gl-dropdown-trigger" data-plain={props.glass === false || undefined} data-glass={controlGlass(glass())}>
      <ControlGlass tone={glass()} />
      <Show when={current()?.icon}>{icon => <img class="gl-dropdown-icon" src={icon()} alt="" />}</Show>
      <span class="gl-dropdown-label">{current()?.label ?? "None"}</span>
      <Icon name="updown" />
      <select class="gl-native" data-native-liquid-glass aria-label={props.label} value={props.value} data-value={props.value}
        onChange={event => props.onChange(event.currentTarget.value as T)}>
        <For each={props.options}>{option => <option value={option.value} data-icon={option.icon}>{option.label}</option>}</For>
      </select>
    </div>
  </div>;
  const [open, setOpen] = createSignal(false);
  let root!: HTMLDivElement, trigger!: HTMLButtonElement, menu: HTMLDivElement | undefined;
  const iconned = () => props.options.some(option => option.icon);
  useInputScope(() => ({ root: open() ? menu : undefined, overlay: true, navigation: true, returnFocus: () => trigger,
    initialFocus: () => menu?.querySelector<HTMLElement>("[aria-selected='true']") ?? menu?.querySelector<HTMLElement>("button"),
    handle: action => { if (action.type !== "back") return false; setOpen(false); return true; } }));
  createTrackedEffect(() => {
    if (!open()) return;
    const outside = (event: MouseEvent) => { if (!root.contains(event.target as Node)) setOpen(false); };
    const owner = root.ownerDocument;
    owner.addEventListener("mousedown", outside, true);
    return () => owner.removeEventListener("mousedown", outside, true);
  });
  const choose = (value: T) => { setOpen(false); trigger.focus(); if (value !== props.value) props.onChange(value); };
  return <div ref={root} class="gl-dropdown">
    <button ref={trigger} type="button" class="gl-dropdown-trigger" aria-label={props.label} aria-expanded={open() ? "true" : "false"} data-plain={props.glass === false || undefined}
      data-glass={controlGlass(glass())} onClick={() => setOpen(!open())}>
      <ControlGlass tone={glass()} />
      <Show when={current()?.icon}>{icon => <img class="gl-dropdown-icon" src={icon()} alt="" />}</Show>
      <span class="gl-dropdown-label">{current()?.label ?? "None"}</span>
      <Icon name="updown" />
    </button>
    <Show when={open()}>
      <div ref={menu} class="gl-dropdown-menu gl-surface" role="listbox" aria-label={props.label}>
        <Glass />
        <div class="gl-dropdown-list">
          <For each={props.options}>{option => <button type="button" role="option" class="gl-dropdown-option" aria-selected={option.value === props.value ? "true" : "false"} onClick={() => choose(option.value)}>
            <span class="gl-dropdown-check"><Show when={option.value === props.value}><Icon name="check" /></Show></span>
            <Show when={iconned()}><img class="gl-dropdown-icon" src={option.icon ?? ""} alt="" style={{ visibility: option.icon ? "visible" : "hidden" }} /></Show>
            <span class="gl-dropdown-label">{option.label}</span>
          </button>}</For>
        </div>
      </div>
    </Show>
  </div>;
}

export type MenuItem = { value: string; label: string; icon: IconName };

export function ContextMenu(props: { x: number; y: number; label: string; items: readonly MenuItem[]; onChoose(value: string): void; onClose(): void }) {
  let menu!: HTMLDivElement;
  useInputScope(() => ({ root: menu, overlay: true, navigation: true, initialFocus: () => menu.querySelector<HTMLElement>("button"),
    handle: action => { if (action.type !== "back") return false; props.onClose(); return true; } }));
  const outside = (event: MouseEvent) => { if (!menu.contains(event.target as Node)) props.onClose(); };
  document.addEventListener("mousedown", outside, true);
  onCleanup(() => document.removeEventListener("mousedown", outside, true));
  return <OverlayPortal>
    <div ref={menu} class="gl-dropdown-menu gl-context gl-surface" role="menu" aria-label={props.label} style={{ left: `${props.x}px`, top: `${props.y}px` }}>
      <Glass />
      <div class="gl-dropdown-list">
        <For each={props.items}>{item => <button type="button" role="menuitem" class="gl-dropdown-option" onClick={() => { props.onClose(); props.onChoose(item.value); }}>
          <Icon name={item.icon} class="gl-dropdown-icon" />
          <span class="gl-dropdown-label">{item.label}</span>
        </button>}</For>
      </div>
    </div>
  </OverlayPortal>;
}

export function TrafficLights(props: { window: Window }) {
  if (MACOS || !windowCaption) return null;
  return <div class="gl-traffic">
    <button type="button" class="gl-light" data-light="close" aria-label="Close" onClick={() => props.window.close()} />
    <button type="button" class="gl-light" data-light="minimize" aria-label="Minimize" onClick={() => void props.window.minimize()} />
    <button type="button" class="gl-light" data-light="zoom" aria-label="Zoom" onClick={() => void props.window.toggleMaximize()} />
  </div>;
}

export function dragArea(target: () => Window, height = Infinity) {
  const inside = (event: MouseEvent) => event.button === 0 && event.clientY < height && (event.target as Node).ownerDocument === target().document
    && !(event.target as Element).closest("button, input, select, textarea, a[href], [role=button], [role=slider]");
  return {
    onMouseDown: (event: MouseEvent) => { if (inside(event)) void target().startDragging(); },
    onDblClick: (event: MouseEvent) => { if (inside(event)) void target().toggleMaximize(); },
  };
}
