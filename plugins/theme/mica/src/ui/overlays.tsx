import { For, Show, createTrackedEffect, createSignal, type ParentProps } from "solid-js";
import { Portal, type JSX } from "@solidjs/web";
import { Dialog as ArkDialog, Menu, useDialogContext, useMenu } from "@ark-ui/solid";
import { Button } from "./actions";
import { embeddedRuntime, useInputScope, useNavigation, type InputAction } from "@polymer-fe/solid/navigation";

type Dismisser = { content: () => HTMLElement | undefined; close(): void };
const dismissers: Dismisser[] = [];
const PRESS_EVENTS = ["pointerdown", "mousedown", "pointerup", "mouseup"] as const;
const dismissOnClick = (event: Event) => {
  const top = dismissers.at(-1), content = top?.content();
  if (!top || !content || !(event.target instanceof Node) || content.contains(event.target)) return;
  event.preventDefault();
  event.stopPropagation();
  if (event.type === "click") top.close();
};

export function useClickOutside(content: () => HTMLElement | undefined, open: () => boolean, close: () => void) {
  createTrackedEffect(() => {
    if (!open()) return;
    const dismisser = { content, close };
    if (!dismissers.length) for (const type of ["click", ...PRESS_EVENTS]) document.addEventListener(type, dismissOnClick, true);
    dismissers.push(dismisser);
    return () => {
      dismissers.splice(dismissers.indexOf(dismisser), 1);
      if (!dismissers.length) for (const type of ["click", ...PRESS_EVENTS]) document.removeEventListener(type, dismissOnClick, true);
    };
  });
}

export function OverlayPortal(props: ParentProps) {
  return <Portal>{props.children}</Portal>;
}

function ScopedContent(props: ParentProps<{ class: string; onAction?: (action: InputAction) => boolean; initialFocus?: () => HTMLElement | null | undefined; returnFocus: () => HTMLElement | null }>) {
  const api = useDialogContext();
  let root!: HTMLDivElement;
  useClickOutside(() => root, () => api().open, () => {
    api().setOpen(false);
    requestAnimationFrame(() => { const opener = props.returnFocus(); if (opener?.isConnected) opener.focus(); });
  });
  useInputScope(() => ({ root, enabled: api().open, overlay: true, navigation: true, returnFocus: props.returnFocus,
    initialFocus: () => props.initialFocus?.() ?? root.querySelector<HTMLElement>("[data-autofocus], [autofocus]"),
    hints: () => [{ action: "activate", label: "Select" }, { action: "back", label: "Back" }],
    handle: action => { if (props.onAction?.(action)) return true; if (action.type !== "back") return false; api().setOpen(false); return true; } }));
  return <ArkDialog.Content ref={root} class={props.class}>{props.children}</ArkDialog.Content>;
}

type OverlayProps = ParentProps<{ open: boolean; onClose(): void; class?: string; onAction?: (action: InputAction) => boolean; initialFocus?: () => HTMLElement | null | undefined }>;

function Overlay(props: OverlayProps & { kind: "modal" | "left" | "right" }) {
  const navigation = useNavigation();
  let opener: HTMLElement | null = null;
  createTrackedEffect(() => { if (props.open) opener = document.activeElement instanceof HTMLElement && document.activeElement !== document.body ? document.activeElement : null; });
  return <ArkDialog.Root open={props.open} modal={!embeddedRuntime} dismissable={details => { if (details.reason === "escape-key") navigation.dispatch({ type: "back", origin: "keyboard", sourceId: null, event: new Event("keyboard-action", { cancelable: true }) }); return false; }} finalFocusEl={() => opener} onOpenChange={details => { if (!details.open) props.onClose(); }}>
    <OverlayPortal><ArkDialog.Backdrop class="mc-backdrop" data-kind={props.kind} /><ArkDialog.Positioner class="mc-overlay-position" data-kind={props.kind}>
      <ScopedContent class={`mc-overlay mc-${props.kind} ${props.class ?? ""}`} onAction={props.onAction} initialFocus={props.initialFocus} returnFocus={() => opener}>{props.children}</ScopedContent>
    </ArkDialog.Positioner></OverlayPortal>
  </ArkDialog.Root>;
}

export function Modal(props: OverlayProps & { title: JSX.Element; description?: JSX.Element; buttons?: JSX.Element }) {
  return <Overlay {...props} kind="modal">
    <ArkDialog.Title class="mc-modal-title">{props.title}</ArkDialog.Title>
    <Show when={props.description}><ArkDialog.Description class="mc-modal-body">{props.description}</ArkDialog.Description></Show>
    {props.children}
    <Show when={props.buttons}><div class="mc-modal-buttons">{props.buttons}</div></Show>
  </Overlay>;
}

export function ConfirmModal(props: { open: boolean; title: string; description: string; confirm: string; danger?: boolean; onConfirm(): void; onClose(): void }) {
  return <Modal open={props.open} onClose={props.onClose} title={props.title} description={props.description}
    buttons={<><Button primary={!props.danger} danger={props.danger} data-autofocus onClick={() => { props.onConfirm(); props.onClose(); }}>{props.confirm}</Button><Button onClick={props.onClose}>Cancel</Button></>} />;
}

export function SidePanel(props: OverlayProps & { side: "left" | "right" | "center" }) {
  return <Overlay {...props} kind={props.side === "center" ? "modal" : props.side} />;
}

export type MenuAction = { label: string; danger?: boolean; disabled?: boolean; run(): void };

export function ContextMenu(props: { open: boolean; onClose(): void; title?: string; actions: readonly MenuAction[]; anchor?: () => HTMLElement | undefined }) {
  let content!: HTMLDivElement;
  const values = () => props.actions.map((action, index) => ({ ...action, value: String(index) })).filter(action => !action.disabled);
  const api = useMenu(() => ({ open: props.open, onOpenChange: details => { if (!details.open) props.onClose(); }, dismissable: details => details.reason !== "interact-outside" && details.reason !== "focus-outside",
    onSelect: details => { props.actions[Number(details.value)]?.run(); props.onClose(); } }));
  const [ready, setReady] = createSignal(false);
  const [place, setPlace] = createSignal<{ top: number; left: number }>();
  createTrackedEffect(() => {
    const anchor = props.open ? props.anchor?.() : undefined;
    if (!anchor) return setPlace(undefined);
    const frame = requestAnimationFrame(() => {
      const box = anchor.getBoundingClientRect(), menu = content.getBoundingClientRect();
      const top = box.bottom + menu.height + 12 > window.innerHeight ? box.top - menu.height - 4 : box.bottom + 4;
      setPlace({ top: Math.max(8, top), left: Math.max(8, Math.min(box.left, window.innerWidth - menu.width - 8)) });
    });
    return () => { cancelAnimationFrame(frame); setPlace(undefined); };
  });
  useClickOutside(() => content, () => props.open, () => props.onClose());
  createTrackedEffect(() => { if (props.open) queueMicrotask(() => { api.api().setHighlightedValue(values()[0]?.value ?? ""); setReady(true); }); else setReady(false); });
  useInputScope(() => ({ root: content, enabled: props.open && ready(), overlay: true, navigation: true, handle: action => {
    if (action.type === "back") { props.onClose(); return true; }
    if (action.origin !== "controller") return false;
    const items = values(), index = items.findIndex(item => item.value === api.api().highlightedValue);
    if (action.type === "activate") { items[index]?.run(); props.onClose(); return true; }
    if (action.type !== "move" || (action.direction !== "up" && action.direction !== "down")) return false;
    const next = items[Math.max(0, Math.min(items.length - 1, index + (action.direction === "up" ? -1 : 1)))];
    if (next) api.api().setHighlightedValue(next.value);
    return true;
  } }));
  return <Menu.RootProvider value={api}><OverlayPortal><div class="mc-menu-layer" data-anchored={props.anchor ? "" : undefined} data-open={props.open || undefined}><Menu.Content ref={content} class="mc-menu mc-context-menu"
    style={!props.anchor ? undefined : place() ? { top: `${place()!.top}px`, left: `${place()!.left}px` } : { visibility: "hidden" }}>
    <Show when={props.title && !props.anchor}><div class="mc-menu-title">{props.title}</div></Show>
    <Menu.List class="mc-menu-list"><For each={props.actions}>{(action, index) => <Menu.Item value={String(index())} disabled={action.disabled} class="mc-menu-item" data-danger={action.danger || undefined}><span>{action.label}</span></Menu.Item>}</For></Menu.List>
  </Menu.Content></div></OverlayPortal></Menu.RootProvider>;
}
