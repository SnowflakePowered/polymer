import { For, Show, createSignal, omit, type ParentProps } from "solid-js";
import type { JSX } from "@solidjs/web";
import { usePluginIcon } from "@polymer-fe/solid/jobs";
import { Icon } from "./icons";

export function PluginIcon(props: { image?: string | null; pluginId?: string; fallback: JSX.Element }) {
  const icon = usePluginIcon(() => props.image ? undefined : props.pluginId);
  return <Artwork src={props.image || icon() || undefined} fallback={props.fallback} />;
}

export function Artwork(props: { src?: string; alt?: string; class?: string; fallback?: JSX.Element }) {
  const [failed, setFailed] = createSignal<string>();
  return <Show when={props.src && props.src !== failed() ? props.src : undefined} fallback={props.fallback}>{src =>
    <img class={props.class} src={src()} alt={props.alt ?? ""} decoding="async" onError={() => setFailed(src())} />
  }</Show>;
}

export type CapsuleProps = JSX.ButtonHTMLAttributes<HTMLButtonElement> & { title: string; subtitle?: string; art?: string; logo?: string; badge?: string; suspended?: string; progress?: number; wide?: boolean; compact?: boolean };

export function Capsule(props: CapsuleProps) {
  const rest = omit(props, "title", "subtitle", "art", "logo", "badge", "suspended", "progress", "wide", "compact", "class");
  return <button type="button" {...rest} class={["mc-capsule", props.class]} data-wide={props.wide || undefined} data-compact={props.compact || undefined} aria-label={props.subtitle ? `${props.title}, ${props.subtitle}` : props.title}>
    <span class="mc-capsule-art">
      <Artwork src={props.art} fallback={<span class="mc-capsule-fallback"><Icon name="controller" size={40} color="#9aa0a8" /><Show when={props.compact}><span>{props.title}</span></Show></span>} />
      <Show when={props.logo}>{logo => <span class="mc-capsule-logo"><img src={logo()} alt="" /></span>}</Show>
      <Show when={props.suspended}>{suspended => <span class="mc-capsule-suspended" title={suspended()}><Icon name="pause" size={16} filled color="#ffffff" /></span>}</Show>
      <Show when={props.progress !== undefined}><span class="mc-capsule-progress"><i style={{ width: `${Math.round((props.progress ?? 0) * 100)}%` }} /></span></Show>
      <Show when={props.compact || props.wide}><span class="mc-capsule-caption"><strong>{props.title}</strong><Show when={props.subtitle}><span>{props.subtitle}</span></Show></span></Show>
    </span>
    <Show when={!props.compact && !props.wide}><span class="mc-capsule-info">
      <strong>{props.title}</strong>
      <Show when={props.subtitle}><span>{props.subtitle}</span></Show>
      <Show when={props.badge}><span class="mc-capsule-status" data-warning><Icon name="error" size={16} color="#fce100" />{props.badge}</span></Show>
    </span></Show>
  </button>;
}

export function Shelf(props: ParentProps<{ title?: string; class?: string }>) {
  const scroll = (event: WheelEvent & { currentTarget: HTMLDivElement }) => {
    if (Math.abs(event.deltaY) <= Math.abs(event.deltaX)) return;
    const row = event.currentTarget, before = row.scrollLeft;
    row.scrollLeft = before + event.deltaY;
    if (row.scrollLeft !== before) event.preventDefault();
  };
  return <section class={["mc-shelf", props.class]}><Show when={props.title}><h2 class="mc-shelf-title">{props.title}</h2></Show><div class="mc-shelf-row" onWheel={scroll}>{props.children}</div></section>;
}

export function CapsuleGrid(props: ParentProps<{ class?: string }>) {
  return <div class={["mc-grid", props.class]}>{props.children}</div>;
}

export function Hero(props: ParentProps<{ title: string; subtitle?: string; art?: string; logo?: string; banner?: string; cover?: string }>) {
  return <header class="mc-hero">
    <span class="mc-hero-backdrop"><Artwork class="mc-hero-art" src={props.art ?? props.cover} /></span>
    <div class="mc-hero-heading">
      <Show when={props.banner ?? props.cover}>{image => <img class="mc-hero-cover" data-banner={props.banner ? "" : undefined} src={image()} alt="" />}</Show>
      <div class="mc-hero-text">
        <Artwork class="mc-hero-logo" src={props.logo} alt={props.title} fallback={<h1>{props.title}</h1>} />
        <Show when={props.subtitle}><span>{props.subtitle}</span></Show>
      </div>
    </div>
    {props.children}
  </header>;
}

export function PlayBar(props: ParentProps<{ action: JSX.Element; stats?: readonly { label: string; value: string }[] }>) {
  return <div class="mc-playbar">
    {props.action}
    <For each={props.stats}>{stat => <div class="mc-playbar-stat"><small>{stat.label}</small><span>{stat.value}</span></div>}</For>
    <div class="mc-playbar-spacer" />
    {props.children}
  </div>;
}

export function Avatar(props: { src?: string; label: string }) {
  return <span class="mc-avatar" title={props.label}><Artwork src={props.src} alt={props.label} fallback={<Icon name="user" color="#9aa0a8" />} /></span>;
}
