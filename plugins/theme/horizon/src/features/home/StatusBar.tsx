import { Show, createSignal, onCleanup } from "solid-js";
import type { BatteryStatus, NetworkStatus } from "@polymer-fe/frontend";
import { useTone } from "../../ui/theme";

const CHARGING = "#3fbf3f";
const same = <T,>(a: T, b: T) => JSON.stringify(a) === JSON.stringify(b);
const clock = () => new Date().toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });

function NetworkIcon(props: { network: NetworkStatus }) {
  const text = useTone(() => "text"), track = useTone(() => "track");
  const label = () => !props.network.connected ? "Not connected" : `${props.network.kind === "ethernet" ? "Wired" : "Wireless"} connection${props.network.internet ? "" : ", no internet"}`;
  return <>{(() => {
    const { connected, internet, kind, strength } = props.network;
    const on = connected && internet ? text() : track();
    const bar = (minimum: number) => (strength ?? 1) >= minimum ? on : track();
    return <svg viewBox="0 0 24 24" width="24" height="24" fill="none" stroke={on} stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" role="img" aria-label={label()}>
      {connected && kind === "ethernet"
        ? <><rect x="8.5" y="3" width="7" height="6" rx="1" /><rect x="2.5" y="15" width="7" height="6" rx="1" /><rect x="14.5" y="15" width="7" height="6" rx="1" /><path d="M12 9v3M6 15v-3h12v3" /></>
        : <><path d="M2.5 9.5a13.5 13.5 0 0 1 19 0" stroke={bar(.67)} /><path d="M6.5 13.7a7.8 7.8 0 0 1 11 0" stroke={bar(.34)} /><circle cx="12" cy="18.3" r="1.6" fill={on} /></>}
      {connected ? null : <path d="M4 3l16 18" stroke={text()} />}
    </svg>;
  })()}</>;
}

function BatteryIcon(props: { battery: BatteryStatus }) {
  const text = useTone(() => "text"), danger = useTone(() => "danger"), surface = useTone(() => "panel");
  const label = () => `Battery${props.battery.level === null ? "" : ` ${Math.round(props.battery.level * 100)}%`}${props.battery.charging ? ", charging" : ""}`;
  return <>{(() => {
    const { level, charging } = props.battery, value = level ?? 1;
    const fill = charging ? CHARGING : value <= .15 ? danger() : text();
    return <svg viewBox="0 0 34 24" width="34" height="24" fill="none" role="img" aria-label={label()}>
      <rect x="2" y="5" width="27" height="14" rx="3.5" stroke={text()} stroke-width="2.2" />
      <path d="M32 10v4" stroke={text()} stroke-width="2.4" stroke-linecap="round" />
      <rect x="4.8" y="7.8" width={Math.max(1.5, 21.4 * value)} height="8.4" rx="1.4" fill={fill} />
      {charging ? <path d="M17.5 2.5 10.5 13h4.6l-1.6 8.5L20.5 11h-4.6Z" fill={text()} stroke={surface()} stroke-width="1.4" stroke-linejoin="round" /> : null}
    </svg>;
  })()}</>;
}

export function StatusBar() {
  const [now, setNow] = createSignal(clock());
  const [network, setNetwork] = createSignal<NetworkStatus | null>(null, { equals: same });
  const [battery, setBattery] = createSignal<BatteryStatus | null>(null, { equals: same });
  const poll = () => {
    void window.Polymer.sys.network().then(setNetwork, () => setNetwork(null));
    void window.Polymer.sys.battery().then(setBattery, () => setBattery(null));
  };
  poll();
  const timers = [setInterval(() => setNow(clock()), 1000), setInterval(poll, 2500)];
  onCleanup(() => timers.forEach(clearInterval));
  return <div class="horizon-home-status">
    <time>{now()}</time>
    <Show when={network()}>{value => <NetworkIcon network={value()} />}</Show>
    <Show when={battery()}>{value => <BatteryIcon battery={value()} />}</Show>
  </div>;
}
