import { For, Show, createSignal, onCleanup } from "solid-js";
import { formatBytes } from "@polymer-fe/frontend/format";
import { usePlayers } from "@polymer-fe/solid/controllers";
import { useDeviceStatus } from "@polymer-fe/solid/device-status";
import { useShell } from "../app/shell";
import { gameImage, tint } from "./bubble";
import type { Notification } from "@polymer-fe/frontend/notifications";
import { Icon, Progress, type IconName } from "./controls";

const HOME = "M12 3 2 12h3v8h5v-6h4v6h5v-8h3z";

function Clock() {
  const format = () => new Date().toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const [time, setTime] = createSignal(format());
  const timer = setInterval(() => setTime(format()), 5000);
  onCleanup(() => clearInterval(timer));
  return <span>{time()}</span>;
}

function Controllers() {
  const players = usePlayers();
  const count = () => players().filter(player => player.controller).length;
  return <Show when={count()}><span class="ob-status-pads"><Icon name="gamepad" />{count()}</span></Show>;
}

const WAVES = ["M4 11.2a6.5 6.5 0 0 1 6.5 6.5", "M4 6.2a11.5 11.5 0 0 1 11.5 11.5", "M4 1.7a16 16 0 0 1 16 16"];
const LAN = "M13.5 2.2h6v5.6h-6zM16.5 8v3.8M2 11.8h29M7.5 12v4M25.5 12v4M4.5 16.2h6v5.6h-6zM22.5 16.2h6v5.6h-6z";
const CHARGES = [
  { bright: ["M5 10 9 8.5 13 11M4 16 10 16 14 13", "M13 12 20 12.5 27 15.5 33 12.5 37 10"], faint: "M15 14.5 20 16 28 17 36 15.5" },
  { bright: ["M5 10 9 9 13 12M4 16 10 17.5 17 16", "M13 12 17 16 23 12.5 28 15 35 14.5 38 18"], faint: "M15 9 20 11 27 10 33 12 37 9" },
];

function Network() {
  const status = useDeviceStatus();
  const network = () => status().network;
  const waves = () => Math.ceil((network()?.strength ?? 1) * WAVES.length);
  return <Show when={network()?.connected}>
    <Show when={network()!.kind === "wifi"}><svg class="ob-wifi" viewBox="0 0 23 24" role="img" aria-label={`Wi-Fi, ${waves()} of ${WAVES.length} bars`}>
      <circle cx="3.6" cy="19" r="3" fill="currentColor" />
      <For each={WAVES}>{(wave, index) => <path d={wave} fill="none" stroke="currentColor" stroke-width="2.4" stroke-opacity={index() < waves() ? 1 : 0.3} />}</For>
    </svg></Show>
    <Show when={network()!.kind === "ethernet"}><svg class="ob-lan" viewBox="0 0 33 24" role="img" aria-label="Wired network"><path d={LAN} fill="none" stroke="currentColor" stroke-width="2.4" /></svg></Show>
  </Show>;
}

/** The whole battery while it charges: dark glass with lightning running in from its terminal. */
function Charge(props: { frame: number }) {
  const strands = () => CHARGES[props.frame];
  return <svg class="ob-charge" viewBox="0 0 48 28" aria-hidden="true">
    <defs>
      <linearGradient id="charge-body" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#34362c" /><stop offset="0.14" stop-color="#4a4b48" /><stop offset="0.15" stop-color="#a9a9a9" /><stop offset="0.27" stop-color="#a0a0a0" /><stop offset="0.28" stop-color="#6a6a6e" /><stop offset="0.56" stop-color="#1b1b20" /><stop offset="0.6" stop-color="#08080c" /><stop offset="1" stop-color="#1c2a06" /></linearGradient>
      <radialGradient id="charge-glow" cx="0.5" cy="0.5" r="0.5"><stop offset="0" stop-color="#c8ff3a" /><stop offset="0.4" stop-color="#a4f01c" stop-opacity="0.7" /><stop offset="1" stop-color="#7cc414" stop-opacity="0" /></radialGradient>
    </defs>
    <rect x="7" y="3.5" width="37" height="21" rx="3" fill="url(#charge-body)" stroke="#4f6a1c" stroke-width="1.6" />
    <rect x="3" y="10" width="4.5" height="8" rx="1" fill="#b4f531" />
    <ellipse cx="6.5" cy="14" rx="8" ry="9" fill="url(#charge-glow)" />
    <ellipse cx="9" cy="13.2" rx="3.6" ry="2.6" fill="#2a3310" />
    <path d={strands().faint} fill="none" stroke="#7fc02c" stroke-opacity="0.45" stroke-width="1.4" />
    <For each={strands().bright}>{path => <>
      <path d={path} fill="none" stroke="#8fdc26" stroke-opacity="0.4" stroke-width="3.4" stroke-linejoin="round" />
      <path d={path} fill="none" stroke="#dcff8c" stroke-width="1.1" stroke-linejoin="round" />
    </>}</For>
  </svg>;
}

function Battery() {
  const status = useDeviceStatus();
  const battery = () => status().battery;
  const level = () => battery()?.level ?? 1;
  return <Show when={battery()}>
    <span class="ob-battery" role="img" aria-label={`Battery ${Math.round(level() * 100)}%`} data-level={Math.max(0, Math.ceil(level() * 4 - 0.4))} data-charging={battery()!.charging ? "" : undefined}>
      <Show when={battery()!.charging} fallback={<i />}><For each={CHARGES}>{(_, frame) => <Charge frame={frame()} />}</For></Show>
    </span>
  </Show>;
}

/** The black bar along the top: the network, home and the open LiveAreas, then controllers, the clock and the battery. */
export function StatusBar(props: { captioned: boolean; onNavigate(): void }) {
  const shell = useShell(), home = shell.home;
  const look = (view: number) => { props.onNavigate(); home.look(view); };
  return <header class="ob-status" data-captioned={props.captioned ? "" : undefined} style={{ background: shell.themes.active()?.bar, color: shell.themes.active()?.indicator }}>
    <nav class="ob-status-areas" aria-label="Open screens">
      <button type="button" tabindex={-1} aria-label="Home" aria-current={home.view() ? undefined : "page"} onClick={() => look(0)}><svg viewBox="0 0 24 24"><path d={HOME} fill="currentColor" /></svg></button>
      <For each={home.areas()}>{(path, index) => <button type="button" tabindex={-1} aria-label={shell.game(path)?.name ?? path} aria-current={home.view() === index() + 1 ? "page" : undefined}
        style={{ "background-color": tint(shell.game(path)?.name ?? path) }} onClick={() => look(index() + 1)}><Show when={gameImage(shell.game(path))}>{src => <img src={src()} alt="" />}</Show></button>}</For>
    </nav>
    <div class="ob-status-network"><Network /></div>
    <div class="ob-status-side"><Controllers /><Clock /><Battery /></div>
  </header>;
}

const NOTICE_ICONS: Record<Notification["state"], IconName> = { running: "refresh", complete: "check", error: "close", info: "info" };

export function NoticeView(props: { item: Notification; seen?: boolean; onDismiss?(): void }) {
  const fraction = () => Math.min(1, (props.item.completed ?? 0) / props.item.total!);
  const detail = () => {
    const { state, kind, message, completed, total } = props.item;
    if (state !== "running") return message;
    const stage = kind === "download" ? "Downloading" : kind === "extract" ? "Extracting" : undefined;
    if (total) return `${stage ?? message} · ${Math.floor(fraction() * 100)}%`;
    if (!stage || completed == null) return message;
    return `${stage} · ${formatBytes(completed)}`;
  };
  return <div class="ob-notice" data-state={props.item.state} data-seen={props.seen ? "" : undefined}>
    <span class="ob-notice-icon"><Show when={props.item.icon} fallback={<Icon name={NOTICE_ICONS[props.item.state]} />}>{src => <img src={src()} alt="" />}</Show></span>
    <div><strong>{props.item.title}</strong>
      <small>{detail()}</small>
      <Show when={props.item.state === "running" && props.item.total}><Progress value={fraction()} /></Show></div>
    <Show when={props.onDismiss}><button type="button" class="ob-notice-dismiss" aria-label={`Dismiss ${props.item.title}`} onClick={() => props.onDismiss?.()}><Icon name="close" /></button></Show>
  </div>;
}

/** The blob in the top right corner, lit with a count until the notifications it lists have been looked at. */
export function Notifications() {
  const shell = useShell(), { notices } = shell;
  const [open, setOpen] = createSignal(false);
  const toggle = () => { if (open()) queueMicrotask(() => notices.see()); setOpen(value => !value); };
  const waiting = () => open() ? 0 : notices.unseen();
  const theme = shell.themes.active;
  const image = () => waiting() ? theme()?.unread : theme()?.notice;
  onCleanup(() => { if (open()) queueMicrotask(() => notices.see()); });
  return <>
    <button type="button" class="ob-blob" tabindex={-1} aria-label="Notifications" data-waiting={waiting() ? "" : undefined} onClick={toggle}
      data-themed={image() ? "" : undefined} style={{ background: image() ? `url("${image()}") center / contain no-repeat` : undefined, color: theme()?.count }}>
      <Show when={waiting()}><span style={{ "text-shadow": theme()?.glow ? "0 0 .45rem " + theme()?.glow : undefined }}>{waiting()}</span></Show>
    </button>
    <Show when={open()}><div class="ob-notices" onClick={event => { if (event.target === event.currentTarget) toggle(); }}>
      <div class="ob-notices-sheet">
        <i class="ob-notices-tail" />
        <div class="ob-notices-list"><For each={notices.items()} fallback={<p>There are no notifications.</p>}>{item => <NoticeView item={item} seen={!item.unseen} onDismiss={() => shell.dismissNotice(item.id)} />}</For></div>
      </div>
    </div></Show>
  </>;
}
