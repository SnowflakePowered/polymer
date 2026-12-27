import { For, Show } from "solid-js";
import type { ControllerMapping } from "@polymer-fe/frontend";
import { useControllerOrder } from "@polymer-fe/solid/controllers";
import { ActionButton, Dialog, OptionStrip, Row } from "../ui/controls";

export function ControllerOrderDialog(props: { mappings: readonly ControllerMapping[]; onDone(): void }) {
  const order = useControllerOrder(() => props.mappings, { onDone: props.onDone });
  return <Dialog open title="Controller order" class="ob-order" onClose={() => void order.commit()}
    buttons={<ActionButton tone="green" label={order.busy() ? "Applying…" : "Done"} focusable data-autofocus onClick={() => void order.commit()} />}>
    <p>Press a button on each controller in the order players should join. Press any key to join with the keyboard.</p>
    <Show when={order.groups().length > 1}>
      <OptionStrip label="Joining" value={order.lesserGroup() ?? ""} options={order.groups().map((group, index) => ({ value: index === 0 ? "" : group[0].target.group, label: group[0].target.group }))} onChange={value => order.setLesserGroup(value || null)} />
    </Show>
    <For each={order.slots()}>{(index, position) => <Row icon="gamepad" caption={`Player ${position() + 1}`} label={order.controllerAt(index)?.name ?? "Waiting"}>
      <Show when={order.controllerAt(index)?.battery?.level != null}><span>{order.controllerAt(index)!.battery!.level}%</span></Show>
    </Row>}</For>
    <For each={order.candidates()}>{candidate => <Row icon="gamepad" caption="Discovered" label={candidate.name}>
      <Show when={!candidate.pairing} fallback={<span>Pairing…</span>}><ActionButton tone="cyan" label="Connect" focusable onClick={() => order.connect(candidate.id)} /></Show>
    </Row>}</For>
    <Show when={!order.ready() || order.discovering() || order.error()}><p>{order.error() || (order.ready() ? "Searching for controllers…" : "Preparing controllers…")}</p></Show>
  </Dialog>;
}
