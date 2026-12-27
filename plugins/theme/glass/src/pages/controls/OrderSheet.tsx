import { For, Show } from "solid-js";
import type { ControllerMapping } from "@polymer-fe/frontend";
import { useControllerOrder } from "@polymer-fe/solid/controllers";
import { padIcon } from "@polymer-fe/controller-assets/icons";
import { Button, Icon, Sheet } from "../../ui/controls";

const DEFAULT_SLOTS = [0, 1, 2, 3];

export function OrderSheet(props: { mappings: readonly ControllerMapping[]; onDone(): void }) {
  let root!: HTMLDivElement;
  const order = useControllerOrder(() => props.mappings, { target: () => root.ownerDocument, onDone: props.onDone });
  const slots = () => order.groups().length ? order.slots() : DEFAULT_SLOTS;
  const done = () => { if (order.ready()) void order.commit(); };
  return <Sheet open title="Controllers" class="gl-order" onClose={done} buttons={<>
    <div class="gl-order-status">
      <span data-unavailable={order.availability().edr === "unavailable" || undefined}>Bluetooth</span>
      <span data-unavailable={order.availability().ble === "unavailable" || undefined}>Bluetooth LE</span>
      <Show when={order.discovering()}><span>Searching…</span></Show>
      <Show when={!order.ready() && !order.error()}><span>Preparing…</span></Show>
    </div>
    <div class="gl-spacer" />
    <Button tone="prominent" label={order.busy() ? "Applying…" : "Done"} data-autofocus onClick={done} />
  </>}>
    <div ref={root}>
      <p class="gl-note">Press a button on each controller in the order players should join. Press any key to join with the keyboard.</p>
      <Show when={order.groups().length > 1}><div class="gl-order-groups">
        <For each={order.groups()}>{(group, index) => {
          const name = group[0].target.group;
          return <Button label={name} pressed={(index() === 0 ? null : name) === order.lesserGroup()} onClick={() => order.setLesserGroup(index() === 0 ? null : name)} />;
        }}</For>
      </div></Show>
      <div class="gl-order-slots" role="list" aria-label="Player order">
        <For each={slots()}>{(index, position) => <div class="gl-order-slot" role="listitem" data-connected={!!order.controllerAt(index) || undefined}>
          <small>Player {position() + 1}</small>
          <Show when={order.controllerAt(index)} fallback={<><Icon name="gamepad" class="gl-order-icon" /><span class="gl-order-name">Press a button</span></>}>{device => <>
            <Show when={device().id !== "keyboardMouse" && padIcon(device(), "colour")} fallback={<Icon name={device().id === "keyboardMouse" ? "keyboard" : "gamepad"} class="gl-order-icon" />}>{art => <div class="gl-order-art" innerHTML={art()} />}</Show>
            <span class="gl-order-name" title={device().name}>{device().name}</span>
            <Show when={device().battery?.level != null && device().battery}>{battery => <small>{battery().level}%{battery().charging ? " · Charging" : ""}</small>}</Show>
          </>}</Show>
        </div>}</For>
      </div>
      <Show when={order.candidates().length}>
        <h3 class="gl-order-heading">Nearby Controllers</h3>
        <For each={order.candidates()}>{candidate => <div class="gl-row">
          <Icon name="gamepad" />
          <div class="gl-row-text"><span>{candidate.name}</span></div>
          <div class="gl-row-actions"><Show when={candidate.pairing} fallback={<Button label="Connect" onClick={() => { if (!order.busy()) order.connect(candidate.id); }} />}><span class="gl-value">Pairing…</span></Show></div>
        </div>}</For>
      </Show>
      <Show when={order.error()}><p class="gl-order-error" role="alert">{order.error()}</p></Show>
    </div>
  </Sheet>;
}
