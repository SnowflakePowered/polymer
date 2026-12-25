import { For, Show, createMemo, createSignal, onCleanup } from "solid-js";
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

/** The black bar along the top: home and the open LiveAreas, then controllers and the clock. */
export function StatusBar(props: { captioned: boolean; onNavigate(): void }) {
  const shell = useShell(), home = shell.home;
  const look = (view: number) => { props.onNavigate(); home.look(view); };
  return <header class="ob-status" data-captioned={props.captioned ? "" : undefined}>
    <nav class="ob-status-areas" aria-label="Open screens">
      <button type="button" tabIndex={-1} aria-label="Home" aria-current={home.view() ? undefined : "page"} onClick={() => look(0)}><svg viewBox="0 0 24 24"><path d={HOME} fill="#ffffff" /></svg></button>
      <For each={home.areas()}>{(path, index) => <button type="button" tabIndex={-1} aria-label={shell.game(path)?.name ?? path} aria-current={home.view() === index() + 1 ? "page" : undefined}
        style={{ "background-color": tint(shell.game(path)?.name ?? path) }} onClick={() => look(index() + 1)}><Show when={gameImage(shell.game(path))}>{src => <img src={src()} alt="" />}</Show></button>}</For>
    </nav>
    <div class="ob-status-side"><Controllers /><Clock /></div>
  </header>;
}

const NOTICE_ICONS: Record<Notification["state"], IconName> = { running: "refresh", complete: "check", error: "close", info: "info" };
const NOTICES = 5;

export function Notice(props: { item: Notification }) {
  return <div class="ob-notice" data-state={props.item.state}>
    <span class="ob-notice-icon"><Show when={props.item.icon} fallback={<Icon name={NOTICE_ICONS[props.item.state]} />}>{src => <img src={src()} alt="" />}</Show></span>
    <div><strong>{props.item.title}</strong>
      <Show when={props.item.state === "running" && props.item.total} fallback={<small>{props.item.message}</small>}><Progress value={(props.item.completed ?? 0) / props.item.total!} /></Show></div>
  </div>;
}

/** The blob in the top right corner, which counts notifications and lists them when pressed. */
export function Notifications() {
  const shell = useShell();
  const [open, setOpen] = createSignal(false);
  const [all, setAll] = createSignal(false);
  const toggle = () => { setAll(false); setOpen(value => !value); };
  const items = createMemo(() => Object.values(shell.state.notifications).reverse());
  const waiting = () => items().filter(item => !item.dismissed).length;
  return <>
    <button type="button" class="ob-blob" tabIndex={-1} aria-label="Notifications" data-waiting={waiting() ? "" : undefined} onClick={toggle}><Show when={waiting()}><span>{waiting()}</span></Show></button>
    <Show when={open()}><div class="ob-notices" onClick={event => { if (event.target === event.currentTarget) toggle(); }}>
      <i class="ob-notices-tail" />
      <div class="ob-notices-sheet">
        <div class="ob-notices-list"><For each={all() ? items() : items().slice(0, NOTICES)} fallback={<p>There are no notifications.</p>}>{item => <Notice item={item} />}</For></div>
        <Show when={!all() && items().length > NOTICES}><button type="button" class="ob-notices-more" tabIndex={-1} onClick={() => setAll(true)}>More</button></Show>
      </div>
    </div></Show>
  </>;
}
