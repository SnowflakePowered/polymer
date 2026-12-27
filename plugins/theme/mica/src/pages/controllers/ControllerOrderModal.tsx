import { For, Show } from "solid-js";
import { useControllerOrder } from "@polymer-fe/solid/controllers";
import { usePauseLease } from "@polymer-fe/solid/game";
import type { ManagedControllerDevice } from "@polymer-fe/frontend";
import { useShell } from "../../app/shell";
import { Button, Icon, Modal, ProgressBar, Throbber } from "../../ui";
import "./controllers.css";

function Battery(props: { device: ManagedControllerDevice }) {
  return <Show when={props.device.battery?.level != null ? props.device.battery : null}>{battery =>
    <span class="mc-order-battery"><ProgressBar value={battery().level! / 100} /><small>{battery().level}%{battery().charging ? " · Charging" : ""}</small></span>
  }</Show>;
}

function Order(props: { onDone(): void }) {
  const shell = useShell();
  const order = useControllerOrder(() => (shell.state.request ?? shell.state.launch?.request)?.controllerTopology.mappings ?? [], { onDone: props.onDone });
  return <Modal open class="mc-order" onClose={() => void order.commit()} title="Controller order" initialFocus={() => document.querySelector<HTMLElement>(".mc-order [data-autofocus]")}
    onAction={action => { if (action.type !== "activate" || document.activeElement?.closest(".mc-order-candidates, .mc-order-groups")) return false; void order.commit(); return true; }}
    description="Press a button on each controller in the order players should join. Press any key to join with the keyboard."
    buttons={<Button primary data-autofocus disabled={order.busy() || !order.ready()} onClick={() => void order.commit()}>{order.busy() ? "Applying…" : "Done"}</Button>}>
    <Show when={order.groups().length > 1}><div class="mc-order-groups mc-actions">
      <Button aria-pressed={order.lesserGroup() === null ? "true" : "false"} onClick={() => order.setLesserGroup(null)}>{order.groups()[0][0].target.group}</Button>
      <For each={order.groups().slice(1)}>{group => <Button aria-pressed={order.lesserGroup() === group[0].target.group ? "true" : "false"} onClick={() => order.setLesserGroup(group[0].target.group)}>{group[0].target.group}</Button>}</For>
    </div></Show>
    <div class="mc-order-players" role="list" aria-label="Player order"><For each={order.slots()}>{(index, position) => <div class="mc-order-player" role="listitem" data-connected={!!order.controllerAt(index) || undefined}>
      <small>Player {position() + 1}</small>
      <Show when={order.controllerAt(index)} fallback={<span class="mc-order-empty"><Icon name="controller" size={40} color="#3e434b" /><span>Waiting</span></span>}>{device => <>
        <Icon name={device().id === "keyboardMouse" ? "key" : "controller"} size={40} />
        <strong title={device().name}>{device().name}</strong>
        <Battery device={device()} />
      </>}</Show>
    </div>}</For></div>
    <Show when={order.candidates().length}><h3 class="mc-section-title">Discovered controllers</h3><div class="mc-order-candidates"><For each={order.candidates()}>{candidate =>
      <div class="mc-field" data-icon=""><div class="mc-field-icon"><Icon name="controller" /></div><div class="mc-field-label">{candidate.name}</div>
        <div class="mc-field-children"><Show when={candidate.pairing} fallback={<Button disabled={order.busy()} onClick={() => order.connect(candidate.id)}>Connect</Button>}><Throbber size="small" label="Pairing" /></Show></div>
      </div>
    }</For></div></Show>
    <div class="mc-order-status">
      <span data-unavailable={order.availability().edr === "unavailable" || undefined}>Bluetooth</span>
      <span data-unavailable={order.availability().ble === "unavailable" || undefined}>Bluetooth LE</span>
      <Show when={order.discovering()}><span class="mc-order-searching"><Throbber size="small" /> Searching</span></Show>
      <Show when={!order.ready() && !order.error()}><span>Preparing controllers…</span></Show>
    </div>
    <Show when={order.error()}><p class="mc-order-error" role="alert">{order.error()}</p></Show>
  </Modal>;
}

export function ControllerOrderModal() {
  const shell = useShell();
  const open = () => shell.state.menu === "order";
  usePauseLease(shell.pauses, () => shell.state.launch, open);
  return <Show when={open()}><Order onDone={() => shell.update(state => { state.menu = null; })} /></Show>;
}
