import { For, Show, createTrackedEffect, createMemo, createSignal, createUniqueId, onSettled, omit, untrack, type ParentProps } from "solid-js";
import { dynamic, type JSX } from "@solidjs/web";
import { Select as ArkSelect, Slider as ArkSlider, Switch, createListCollection, useSelect, useSlider, useSwitch } from "@ark-ui/solid";
import { useFocusRing, useInputScope, useNavigation, type Direction } from "./input";
import { useFocused } from "./icons";
import { OverlayPortal, useClickOutside } from "./overlays";

export type FieldProps = { label: JSX.Element; description?: JSX.Element; disabled?: boolean; bottomSeparator?: "standard" | "thick" | "none"; childrenBelow?: boolean };

/** A Steam settings row: label and control on one line, description underneath. */
export function Field(props: ParentProps<FieldProps & { icon?: JSX.Element; onActivate?: () => void; focusable?: boolean }>) {
  const navigation = useNavigation();
  let row!: HTMLElement;
  const target = (element: HTMLElement) => element.hasAttribute("disabled") || element.hasAttribute("data-disabled") ? undefined : element.tagName === "BUTTON" || element.getAttribute("tabindex") === "0" ? element : navigation.items(element)[0];
  useInputScope(() => ({ root: row, handle: action => {
    if (action.type === "move" && action.direction === "right" && props.onActivate && !props.disabled) { props.onActivate(); return true; }
    if (action.type !== "move" || (action.direction !== "up" && action.direction !== "down")) return false;
    let sibling = action.direction === "up" ? row.previousElementSibling : row.nextElementSibling;
    while (sibling && !(sibling instanceof HTMLElement && sibling.classList.contains("vp-field") && target(sibling))) sibling = action.direction === "up" ? sibling.previousElementSibling : sibling.nextElementSibling;
    if (!(sibling instanceof HTMLElement)) return false;
    const next = target(sibling);
    if (!next) return false;
    next.focus();
    next.scrollIntoView?.({ block: "nearest" });
    return true;
  } }));
  onSettled(() => {
    const leaveInput = (event: KeyboardEvent) => {
      if ((event.key !== "ArrowUp" && event.key !== "ArrowDown") || !(event.target as HTMLElement).matches("input.vp-text-input")) return;
      navigation.dispatch({ type: "move", direction: event.key === "ArrowUp" ? "up" : "down", origin: "keyboard", sourceId: null, event });
    };
    row.addEventListener("keydown", leaveInput);
    return () => row.removeEventListener("keydown", leaveInput);
  });
  const RowElement = dynamic(() => props.onActivate ? "button" : "div");
  return <RowElement ref={(element: HTMLElement) => { row = element; }} type={props.onActivate ? "button" : undefined} class="vp-field" data-nav-group
    data-separator={props.bottomSeparator ?? "standard"} data-below={props.childrenBelow || undefined} data-icon={props.icon ? "" : undefined} data-disabled={props.disabled || undefined}
    disabled={props.onActivate ? props.disabled : undefined} tabindex={props.focusable && !props.disabled ? 0 : undefined} onClick={() => props.onActivate?.()}>
    <Show when={props.icon}><div class="vp-field-icon">{props.icon}</div></Show>
    <div class="vp-field-label">{props.label}</div>
    <Show when={props.children}>{children => <div class="vp-field-children">{children()}</div>}</Show>
    <Show when={props.onActivate}><svg class="vp-field-next" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="m9 5 7 7-7 7" /></svg></Show>
    <Show when={props.description}><div class="vp-field-description">{props.description}</div></Show>
  </RowElement>;
}

const nativeInput = (disabled: () => boolean | undefined, set: (checked: boolean) => void) => (event: InputEvent) => {
  if (!disabled() && (event.data === "true" || event.data === "false")) set(event.data === "true");
};

export function Toggle(props: { checked: boolean; disabled?: boolean; label: string; onChange(checked: boolean): void }) {
  let root!: HTMLLabelElement;
  useFocusRing(() => root, () => root);
  const api = useSwitch(() => ({ checked: props.checked, disabled: props.disabled, onCheckedChange: details => props.onChange(details.checked) }));
  useInputScope(() => ({ root, handle: action => {
    if (action.origin !== "controller" || action.type !== "activate") return false;
    if (!props.disabled) api().toggleChecked();
    return true;
  } }));
  return <Switch.RootProvider ref={root} value={api} class="vp-toggle"><Switch.Control class="vp-toggle-track"><Switch.Thumb class="vp-toggle-thumb" /></Switch.Control>
    <Switch.HiddenInput aria-label={props.label} class="vp-hidden-input" onInput={nativeInput(() => props.disabled, checked => api().setChecked(checked))} /></Switch.RootProvider>;
}

export function ToggleField(props: FieldProps & { checked: boolean; label: string; onChange(checked: boolean): void }) {
  const field = omit(props, "checked", "onChange");
  return <Field {...field}><Toggle label={props.label} checked={props.checked} disabled={props.disabled} onChange={props.onChange} /></Field>;
}

export function Slider(props: { label: string; value: number; min?: number; max?: number; step?: number; notches?: readonly string[]; disabled?: boolean; format?: (value: number) => string; onChange(value: number): void }) {
  const navigation = useNavigation();
  let root!: HTMLDivElement;
  const [value, setValue] = createSignal(untrack(() => props.value));
  const api = useSlider(() => ({ getAriaLabel: () => props.label, thumbAlignment: "contain", thumbSize: { width: 24, height: 24 }, value: [value()], min: props.min ?? 0, max: props.max ?? 100, step: props.step ?? 1, disabled: props.disabled,
    onValueChange: details => { setValue(details.value[0]); props.onChange(details.value[0]); } }));
  createTrackedEffect(() => { const next = props.value; if (!api().dragging) setValue(next); });
  useInputScope(() => ({ root, handle: action => {
    if (action.type !== "move" || props.disabled) return false;
    if (action.direction === "left") { api().decrement(0); return true; }
    if (action.direction === "right") { api().increment(0); return true; }
    return false;
  } }));
  onSettled(() => {
    const directions: Record<string, Direction> = { ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right" };
    const keydown = (event: KeyboardEvent) => {
      if (!directions[event.key]) return;
      navigation.dispatch({ type: "move", direction: directions[event.key], origin: "keyboard", sourceId: null, event });
      event.stopPropagation();
    };
    const focusin = (event: FocusEvent) => { event.stopPropagation(); navigation.focusChanged(); };
    root.addEventListener("keydown", keydown, true);
    root.addEventListener("focusin", focusin, true);
    return () => { root.removeEventListener("keydown", keydown, true); root.removeEventListener("focusin", focusin, true); };
  });
  return <ArkSlider.RootProvider ref={root} value={api} class="vp-slider">
    <ArkSlider.Control class="vp-slider-control">
      <ArkSlider.Track class="vp-slider-track"><ArkSlider.Range class="vp-slider-range" /></ArkSlider.Track>
      <ArkSlider.Thumb index={0} class="vp-slider-handle" aria-label={props.label}><span class="vp-slider-knob" /><ArkSlider.HiddenInput class="vp-hidden-input" /></ArkSlider.Thumb>
    </ArkSlider.Control>
    <Show when={props.notches?.length}><div class="vp-slider-notches"><For each={props.notches}>{(notch, index) => <span class="vp-slider-notch" data-active={index() / Math.max(1, props.notches!.length - 1) <= api().getThumbPercent(0) + 1e-9 || undefined}><i /><small>{notch}</small></span>}</For></div></Show>
    <ArkSlider.ValueText class="vp-slider-value">{props.format ? props.format(value()) : value()}</ArkSlider.ValueText>
  </ArkSlider.RootProvider>;
}

export function SliderField(props: FieldProps & Parameters<typeof Slider>[0]) {
  const field = omit(props, "value", "min", "max", "step", "notches", "format", "onChange");
  return <Field {...field} childrenBelow><Slider {...props} /></Field>;
}

export type DropdownOption = { value: string; label: string; disabled?: boolean };
const CANCEL: DropdownOption = { value: " cancel", label: "Cancel" };

export function Dropdown(props: { label: string; value: string | null; options: readonly DropdownOption[]; disabled?: boolean; placeholder?: string; onChange(value: string): void }) {
  const navigation = useNavigation();
  const id = createUniqueId();
  let root!: HTMLDivElement, popup!: HTMLDivElement, list!: HTMLDivElement, trigger!: HTMLButtonElement;
  const [open, setOpen] = createSignal(false);
  const [focused, focus] = useFocused();
  const collection = createMemo(() => createListCollection({ items: [...props.options, CANCEL] }));
  const api = useSelect<DropdownOption>(() => ({ ids: { trigger: `${id}-trigger` }, collection: collection(), value: props.value === null ? [] : [props.value], open: open(), popupType: "dialog", disabled: props.disabled, dismissable: details => details.reason === "escape-key",
    scrollToIndexFn: details => details.getElement()?.scrollIntoView?.({ block: "nearest" }),
    onOpenChange: details => setOpen(details.open), onValueChange: details => { setOpen(false); const value = details.value[0]; if (value !== undefined && value !== CANCEL.value) props.onChange(value); } }));
  const selected = () => props.options.find(option => option.value === props.value)?.label ?? props.placeholder ?? "";
  createTrackedEffect(() => {
    if (!open()) return;
    queueMicrotask(() => { if (open()) api().setHighlightedValue(props.value ?? props.options.find(option => !option.disabled)?.value ?? ""); });
  });
  useFocusRing(() => list, () => { api().highlightedValue; return open() ? list?.querySelector("[data-highlighted]") : null; });
  useClickOutside(() => popup, open, () => setOpen(false));
  useInputScope(() => ({ root, handle: action => {
    if (action.origin !== "controller" || action.type !== "activate") return false;
    if (!props.disabled) setOpen(true);
    return true;
  } }));
  useInputScope(() => ({ root: popup, enabled: open(), overlay: true, navigation: true, initialFocus: () => list, returnFocus: () => trigger,
    hints: () => [{ action: "activate", label: "Select" }, { action: "back", label: "Cancel" }],
    handle: action => {
      if (action.type === "back") { setOpen(false); return true; }
      if (action.origin === "keyboard") return false;
      const enabled = [...props.options, CANCEL].filter(option => !option.disabled);
      if (action.type === "activate") { const value = api().highlightedValue; if (value) api().selectValue(value); return true; }
      const step = action.type === "previous" ? -5 : action.type === "next" ? 5 : action.direction === "up" ? -1 : action.direction === "down" ? 1 : 0;
      if (!step) return false;
      const index = enabled.findIndex(option => option.value === api().highlightedValue);
      const next = enabled[Math.max(0, Math.min(enabled.length - 1, index + step))];
      if (next) api().setHighlightedValue(next.value);
      return true;
    } }));
  onSettled(() => {
    const closedArrows = (event: KeyboardEvent) => {
      const directions: Record<string, Direction> = { ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right" };
      if (open() || !directions[event.key]) return;
      navigation.dispatch({ type: "move", direction: directions[event.key], origin: "keyboard", sourceId: null, event });
      event.preventDefault();
    };
    trigger.addEventListener("keydown", closedArrows, true);
    return () => trigger.removeEventListener("keydown", closedArrows, true);
  });
  return <ArkSelect.RootProvider ref={root} value={api} class="vp-dropdown">
    <ArkSelect.Control><ArkSelect.Trigger {...focus} ref={element => { trigger = element; }} class="vp-dropdown-button" aria-label={props.label}><span class="vp-dropdown-label">{selected()}</span>{(() => { const paint = focused() || open() ? "#23262e" : "#dcdedf"; return <svg class="vp-dropdown-caret" viewBox="0 0 24 24" width="16" height="16" aria-hidden="true"><path d="M3 8h18l-9 9z" fill={paint} /></svg>; })()}</ArkSelect.Trigger></ArkSelect.Control>
    <ArkSelect.HiddenSelect class="vp-hidden-input" ref={element => {
      const select = element as HTMLElement;
      if (!("options" in select)) Object.defineProperty(select, "options", { get: () => [...select.children].filter(child => child.tagName === "OPTION") });
    }} />
    <OverlayPortal><div class="vp-menu-layer" data-open={open() || undefined}><ArkSelect.Content ref={popup} class="vp-menu" tabindex={-1}>
      <ArkSelect.List ref={list} class="vp-menu-list">
        <For each={props.options}>{option => <ArkSelect.Item item={option} class="vp-menu-item"><ArkSelect.ItemText>{option.label}</ArkSelect.ItemText></ArkSelect.Item>}</For>
        <div class="vp-menu-separator" />
        <ArkSelect.Item item={CANCEL} class="vp-menu-item"><ArkSelect.ItemText>{CANCEL.label}</ArkSelect.ItemText></ArkSelect.Item>
      </ArkSelect.List>
    </ArkSelect.Content></div></OverlayPortal>
  </ArkSelect.RootProvider>;
}

export function DropdownField(props: FieldProps & Parameters<typeof Dropdown>[0]) {
  const field = omit(props, "value", "options", "placeholder", "onChange");
  return <Field {...field}><Dropdown {...props} /></Field>;
}

export function TextField(props: FieldProps & { label: string; value: string; placeholder?: string; onChange(value: string): void }) {
  return <Field label={props.label} description={props.description} bottomSeparator={props.bottomSeparator} childrenBelow>
    <input class="vp-text-input" aria-label={props.label} value={props.value} placeholder={props.placeholder} disabled={props.disabled} onInput={event => props.onChange(event.currentTarget.value)} />
  </Field>;
}

export function NumberField(props: FieldProps & { label: string; value: number; min?: number; max?: number; step?: number; onChange(value: number): void }) {
  let root!: HTMLDivElement;
  const step = () => props.step ?? 1;
  const clamp = (value: number) => Math.min(props.max ?? Infinity, Math.max(props.min ?? -Infinity, value));
  useInputScope(() => ({ root, handle: action => {
    if (action.origin !== "controller" || action.type !== "move" || props.disabled) return false;
    if (action.direction !== "left" && action.direction !== "right") return false;
    props.onChange(clamp(+(props.value + (action.direction === "left" ? -step() : step())).toFixed(6)));
    return true;
  } }));
  return <Field label={props.label} description={props.description} bottomSeparator={props.bottomSeparator}>
    <div ref={root} class="vp-number"><button type="button" class="vp-number-step" aria-label={`Decrease ${props.label}`} disabled={props.disabled} onClick={() => props.onChange(clamp(props.value - step()))}><span>−</span></button>
      <input class="vp-text-input" inputmode="decimal" aria-label={props.label} value={String(props.value)} disabled={props.disabled} onChange={event => { const value = Number(event.currentTarget.value); if (Number.isFinite(value)) props.onChange(clamp(value)); }} />
      <button type="button" class="vp-number-step" aria-label={`Increase ${props.label}`} disabled={props.disabled} onClick={() => props.onChange(clamp(props.value + step()))}><span>+</span></button></div>
  </Field>;
}
