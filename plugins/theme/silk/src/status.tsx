import { createSignal, onCleanup, Show } from "solid-js";
import { useUserInfo } from "@polymer-fe/solid/settings";
import { useDeviceStatus } from "@polymer-fe/solid/device-status";
import { Glyph, Hint } from "./glyph";
import type { Cocoon } from "./theme";

export function Accounts(props: { theme: Cocoon; open(): void }) {
  const profile = useUserInfo();
  return <div class="accounts surface" role="button" aria-label="Accounts" onClick={props.open}>
    <Hint name="L1" />
    <Show when={profile()?.avatarUrl} fallback={<Glyph name="people" theme={props.theme} />}>
      {url => <img src={url()} />}
    </Show>
    <Show when={profile()?.username}>{name => <div class="folder-name">{name()}</div>}</Show>
  </div>;
}

export function Clock(props: { theme: Cocoon; clock24: boolean; count?: string; open(): void }) {
  const status = useDeviceStatus();
  const [now, setNow] = createSignal(new Date());
  const timer = setInterval(() => setNow(new Date()), 15000);
  onCleanup(() => clearInterval(timer));
  const time = () => {
    const hour = now().getHours();
    const h = props.clock24 ? String(hour).padStart(2, "0") : hour % 12 || 12;
    return h + ":" + String(now().getMinutes()).padStart(2, "0") + (props.clock24 ? "" : hour < 12 ? " AM" : " PM");
  };
  return <div class="clock surface" onClick={props.open}>
    <Hint name="R1" />
    <Show when={props.count}>{count =>
      <div class="clock-bell" role="status" aria-label={count() + " notifications"}>
        <Glyph name={"bell_count_" + count().length} theme={props.theme} />
        <div class="clock-count" data-digits={count().length}>{count()}</div>
      </div>
    }</Show>
    <div class="signal"><Show when={status().network}>{network =>
      <Glyph name={network().connected ? "wifi" : "no_internet"} theme={props.theme} tint={network().connected} />
    }</Show></div>
    <div class="power"><Show when={status().battery}>{battery =>
      <Glyph name={battery().charging ? "battery_charging" : "battery_" + 25 * Math.max(1, Math.ceil((battery().level ?? 1) * 4))} theme={props.theme} />
    }</Show></div>
    <div class="time">{time()}</div>
  </div>;
}

export function Wallpaper(props: { theme: Cocoon; external?: boolean; video(active: boolean): void }) {
  const external = !!props.external;
  const name = external ? "wallpaper external" : "wallpaper";
  const src = props.theme.wallpaper(external);
  if (!src) return null;
  if (!/\.(mp4|webm|m4v)(?:[?#]|$)/i.test(src)) return <img class={name} src={src} />;
  const [failed, setFailed] = createSignal(false);
  if (!external) props.video(true);
  return <Show when={!failed()} fallback={<Show when={props.theme.wallpaper(external, true)}>{image =>
    <img class={name} src={image()} />
  }</Show>}>
    <video class={name} muted loop autoplay onError={() => { if (!external) props.video(false); setFailed(true); }} src={src} />
  </Show>;
}
