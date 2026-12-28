import { Show, type ParentProps } from "solid-js";
import { Motion } from "solid-motion";
import { Progress as ArkProgress } from "@ark-ui/solid";
import { IconButton } from "./actions";
import { BannerImage, Icon, type IconName } from "./media";

export function Progress(props: { label: string; completed?: number; total?: number }) {
  const value = () => props.completed !== undefined && props.total && props.total > 0 ? Math.max(0, Math.min(100, props.completed / props.total * 100)) : null;
  return <ArkProgress.Root class="hz-progress" value={value()}><ArkProgress.Label class="hz-visually-hidden">{props.label}</ArkProgress.Label><ArkProgress.Track><ArkProgress.Range /></ArkProgress.Track></ArkProgress.Root>;
}
export function Spinner(props: { label?: string }) { return <span class="hz-spinner" role="status" aria-label={props.label ?? "Loading"} />; }
export function Badge(props: ParentProps<{ danger?: boolean }>) { return <span class="hz-badge" data-danger={props.danger || undefined}>{props.children}</span>; }
export function Toast(props: ParentProps<{ title: string; message: string; icon?: string; symbol?: IconName; error?: boolean; onDismiss: () => void }>) {
  const reduced = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
  const hidden = { opacity: 0, transform: "translateX(-1.5rem)" };
  return <Motion.section class="hz-toast" data-error={props.error || undefined} role={props.error ? "alert" : "status"}
    initial={reduced ? false : hidden} animate={{ opacity: 1, transform: "translateX(0rem)" }}
    transition={{ duration: .15, ease: "easeOut" }}
    exit={reduced ? undefined : { ...hidden, transition: { duration: .12, ease: "easeIn" } }}>
    <Show when={props.icon} fallback={<Icon name={props.symbol ?? "info"} class="hz-toast-icon" tone="onBrand" />}>
      {icon => <BannerImage class="hz-toast-icon" src={icon()} />}
    </Show>
    <div><strong>{props.title}</strong><Show when={props.message}><p>{props.message}</p></Show>{props.children}</div>
    <IconButton icon="close" tone="onBrand" label={`Dismiss ${props.title}`} onClick={props.onDismiss} />
  </Motion.section>;
}
export function JobIndicator(props: { title: string; message: string; completed?: number; total?: number; onOpen: () => void }) {
  return <button type="button" class="hz-job" aria-label={`${props.title}: ${props.message}`} title={`${props.title}: ${props.message}`} onClick={props.onOpen}><span>{props.title}</span><Progress label={props.message} completed={props.completed} total={props.total} /></button>;
}
export function EmptyState(props: ParentProps<{ title: string; description?: string }>) {
  return <section class="hz-empty-state"><h2>{props.title}</h2><Show when={props.description}><p>{props.description}</p></Show>{props.children}</section>;
}
export function ErrorState(props: ParentProps<{ message: string }>) { return <section class="hz-error" role="alert"><p>{props.message}</p>{props.children}</section>; }
