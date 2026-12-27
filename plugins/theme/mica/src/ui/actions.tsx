import { Show, omit } from "solid-js";
import type { JSX } from "@solidjs/web";
import { Icon, type IconName } from "./icons";

export type ButtonProps = JSX.ButtonHTMLAttributes<HTMLButtonElement> & { primary?: boolean; danger?: boolean; "data-autofocus"?: boolean };

export function Button(props: ButtonProps) {
  const rest = omit(props, "primary", "danger", "class", "children");
  return <button type="button" {...rest} class={["mc-button", props.class]} data-primary={props.primary || undefined} data-danger={props.danger || undefined}><span>{props.children}</span></button>;
}

export function IconButton(props: ButtonProps & { icon: IconName; label: string }) {
  const rest = omit(props, "icon", "label", "class");
  return <button type="button" {...rest} class={["mc-icon-button", props.class]} aria-label={props.label} title={props.label}><Icon name={props.icon} color="#ffffff" /></button>;
}

export function PlayButton(props: ButtonProps & { state?: "play" | "launching" | "running" }) {
  const rest = omit(props, "state", "class");
  return <button type="button" {...rest} class={["mc-play-button", props.class]} data-state={props.state ?? "play"} disabled={props.state === "launching" || rest.disabled}>
    <Show when={props.state !== "launching"} fallback={<span class="mc-throbber mc-throbber-small" aria-hidden="true" />}><Icon name={props.state === "running" ? "stop" : "play"} /></Show>
    <span>{props.state === "launching" ? "Launching" : props.state === "running" ? "Stop" : "Play"}</span>
  </button>;
}
