import { For, Show, createMemo, createResource, createSignal, onCleanup } from "solid-js";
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
  const connected = () => window.Polymer.controllers.players.filter(player => player.controller).length;
  const [players, setPlayers] = createSignal(connected());
  const changed = () => setPlayers(connected());
  window.Polymer.controllers.addEventListener("playerchange", changed);
  onCleanup(() => window.Polymer.controllers.removeEventListener("playerchange", changed));
  return <Show when={players()}><span class="ob-status-pads"><Icon name="gamepad" />{players()}</span></Show>;
}

const STATUS_MS = 10000;
const WAVES = ["M4 11.2a6.5 6.5 0 0 1 6.5 6.5", "M4 6.2a11.5 11.5 0 0 1 11.5 11.5", "M4 1.7a16 16 0 0 1 16 16"];
const LAN = "M13.5 2.2h6v5.6h-6zM16.5 8v3.8M2 11.8h29M7.5 12v4M25.5 12v4M4.5 16.2h6v5.6h-6zM22.5 16.2h6v5.6h-6z";
const SPARKS = ["M1 12 6 7 14 12 22 8 30 13 38 6M4 14 12 10 20 15 28 10 36 15", "M1 11 7 14 15 9 23 13 31 9 38 15M4 9 13 13 21 8 29 14 37 10"];

function useStatus<T>(read: () => Promise<T | null>) {
  const [status, { refetch }] = createResource(() => read().catch(() => null));
  const timer = setInterval(() => void refetch(), STATUS_MS);
  onCleanup(() => clearInterval(timer));
  return () => status.latest;
}

function Network() {
  const network = useStatus(() => window.Polymer.sys.network());
  const waves = () => Math.ceil((network()?.strength ?? 1) * WAVES.length);
  return <Show when={network()?.connected}>
    <Show when={network()!.kind === "wifi"}><svg class="ob-wifi" viewBox="0 0 23 24" role="img" aria-label={`Wi-Fi, ${waves()} of ${WAVES.length} bars`}>
      <circle cx="3.6" cy="19" r="3" fill="#ffffff" />
      <For each={WAVES}>{(wave, index) => <path d={wave} fill="none" stroke="#ffffff" stroke-width="2.4" stroke-opacity={index() < waves() ? 1 : 0.3} />}</For>
    </svg></Show>
    <Show when={network()!.kind === "ethernet"}><svg class="ob-lan" viewBox="0 0 33 24" role="img" aria-label="Wired network"><path d={LAN} fill="none" stroke="#ffffff" stroke-width="2.4" /></svg></Show>
  </Show>;
}

function Battery() {
  const battery = useStatus(() => window.Polymer.sys.battery());
  const level = () => battery()?.level ?? 1;
  return <Show when={battery()}>
    <span class="ob-battery" role="img" aria-label={`Battery ${Math.round(level() * 100)}%`} data-level={Math.max(0, Math.ceil(level() * 4 - 0.4))}>
      <i />
      <Show when={battery()!.charging}><For each={SPARKS}>{spark => <svg viewBox="0 0 39 22"><path d={spark} fill="none" stroke="#f0ff9a" stroke-width="1.6" /></svg>}</For></Show>
    </span>
  </Show>;
}

/** The black bar along the top: the network, home and the open LiveAreas, then controllers, the clock and the battery. */
export function StatusBar(props: { captioned: boolean; onNavigate(): void }) {
  const shell = useShell(), home = shell.home;
  const look = (view: number) => { props.onNavigate(); home.look(view); };
  return <header class="ob-status" data-captioned={props.captioned ? "" : undefined}>
    <nav class="ob-status-areas" aria-label="Open screens">
      <button type="button" tabIndex={-1} aria-label="Home" aria-current={home.view() ? undefined : "page"} onClick={() => look(0)}><svg viewBox="0 0 24 24"><path d={HOME} fill="#ffffff" /></svg></button>
      <For each={home.areas()}>{(path, index) => <button type="button" tabIndex={-1} aria-label={shell.game(path)?.name ?? path} aria-current={home.view() === index() + 1 ? "page" : undefined}
        style={{ "background-color": tint(shell.game(path)?.name ?? path) }} onClick={() => look(index() + 1)}><Show when={gameImage(shell.game(path))}>{src => <img src={src()} alt="" />}</Show></button>}</For>
    </nav>
    <div class="ob-status-network"><Network /></div>
    <div class="ob-status-side"><Controllers /><Clock /><Battery /></div>
  </header>;
}

const NOTICE_ICONS: Record<Notification["state"], IconName> = { running: "refresh", complete: "check", error: "close", info: "info" };

export function Notice(props: { item: Notification }) {
  return <div class="ob-notice" data-state={props.item.state} data-seen={props.item.dismissed ? "" : undefined}>
    <span class="ob-notice-icon"><Show when={props.item.icon} fallback={<Icon name={NOTICE_ICONS[props.item.state]} />}>{src => <img src={src()} alt="" />}</Show></span>
    <div><strong>{props.item.title}</strong>
      <Show when={props.item.state === "running" && props.item.total} fallback={<small>{props.item.message}</small>}><Progress value={(props.item.completed ?? 0) / props.item.total!} /></Show></div>
  </div>;
}

/** The blob in the top right corner, which counts notifications and lists them when pressed. */
export function Notifications() {
  const shell = useShell();
  const [open, setOpen] = createSignal(false);
  const toggle = () => setOpen(value => !value);
  const items = createMemo(() => Object.values(shell.state.notifications).reverse());
  const waiting = () => items().filter(item => !item.dismissed).length;
  return <>
    <button type="button" class="ob-blob" tabIndex={-1} aria-label="Notifications" data-waiting={waiting() ? "" : undefined} onClick={toggle}><Show when={waiting()}><span>{waiting()}</span></Show></button>
    <Show when={open()}><div class="ob-notices" onClick={event => { if (event.target === event.currentTarget) toggle(); }}>
      <div class="ob-notices-sheet">
        <i class="ob-notices-tail" />
        <div class="ob-notices-list"><For each={items()} fallback={<p>There are no notifications.</p>}>{item => <Notice item={item} />}</For></div>
      </div>
    </div></Show>
  </>;
}
