import { omit, Show, type ParentProps } from "solid-js";
import { type JSX } from "@solidjs/web";
import { Icon, type IconName } from "./media";
import type { Tone } from "./palette";
import { useInputScope } from "./input";

export type ButtonProps = JSX.ButtonHTMLAttributes<HTMLButtonElement> & { appearance?: "primary" | "secondary" | "danger"; pending?: boolean };
export function Button(props: ButtonProps) {
  const rest = omit(props, "appearance", "pending", "class", "children", "disabled");
  return <button type="button" {...rest} class={["hz-button", props.class]} data-appearance={props.appearance ?? "secondary"} aria-busy={props.pending ? "true" : undefined} disabled={props.disabled || props.pending}>
    <Show when={props.pending}><span class="hz-spinner" aria-hidden="true" /></Show>{props.children}
  </button>;
}
export function IconButton(props: ButtonProps & { icon?: IconName; label: string; tone?: Tone }) {
  const rest = omit(props, "icon", "label", "tone", "children");
  return <Button {...rest} aria-label={props.label} title={props.label}><Show when={props.icon}>{icon => <Icon name={icon()} tone={props.tone ?? (rest.appearance === "primary" ? "onAction" : rest.appearance === "danger" ? "danger" : "action")} />}</Show>{props.children}</Button>;
}
export function ActionRow(props: ButtonProps & { description?: string; next?: boolean }) {
  const rest = omit(props, "description", "children", "class", "next");
  let root!: HTMLButtonElement;
  useInputScope(() => ({ root, handle: action => {
    if (action.type !== "move" || action.direction !== "right" || !props.next || root.disabled) return false;
    root.click(); return true;
  } }));
  return <Button {...rest} ref={root} class={["hz-action-row", props.class]}><span>{props.children}<Show when={props.description}><small>{props.description}</small></Show></span><Show when={props.next}><svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="m9 5 7 7-7 7" /></svg></Show></Button>;
}
export function ActionGroup(props: ParentProps) { return <div class="hz-actions">{props.children}</div>; }
