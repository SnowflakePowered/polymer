import { For, Show, createSignal, onCleanup, onMount } from "solid-js";
import { ControllerOrder } from "@polymer-fe/frontend/controller-order";
import type { ControllerMapping } from "@polymer-fe/frontend";
import { ActionButton, Dialog, OptionStrip, Row } from "../ui/controls";

const NAVIGATION_KEYS = new Set(["Escape", "Enter", "Tab", " ", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Shift", "PageUp", "PageDown"]);

export function ControllerOrderDialog(props: { mappings: readonly ControllerMapping[]; onDone(): void }) {
  const order = new ControllerOrder(window.Polymer.controllers, props.mappings);
  const [revision, setRevision] = createSignal(0);
  const [error, setError] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const read = <T,>(value: () => T) => () => { revision(); return value(); };
  const slots = read(() => order.slots), candidates = read(() => order.candidates), ready = read(() => !!order.session);
  const discovering = read(() => order.discovering), lesser = read(() => order.lesserGroup);
  const at = (index: number) => { revision(); return order.controllerAt(index); };
  const fail = (reason: unknown) => setError(reason instanceof Error ? reason.message : String(reason));
  const done = async () => {
    if (busy()) return;
    setBusy(true);
    try { await order.commit(); props.onDone(); } catch (reason) { fail(reason); setBusy(false); }
  };
  onMount(() => {
    const changed = () => setRevision(value => value + 1);
    const failed = (event: Event) => fail((event as CustomEvent<unknown>).detail);
    const keyboard = (event: KeyboardEvent) => {
      if (window.Polymer.controllers.availability.keyboardMouse !== "available" || NAVIGATION_KEYS.has(event.key) || event.repeat || !order.session || order.players.some(player => player.controller?.id === "keyboardMouse")) return;
      void order.join({ kind: "keyboardMouse" }).catch(fail);
    };
    order.addEventListener("change", changed);
    order.addEventListener("error", failed);
    window.addEventListener("keydown", keyboard);
    void order.start().catch(fail);
    onCleanup(() => {
      window.removeEventListener("keydown", keyboard);
      order.removeEventListener("change", changed);
      order.removeEventListener("error", failed);
      order.dispose();
    });
  });
  return <Dialog open title="Controller order" class="sk-order" onClose={() => void done()}
    buttons={<ActionButton tone="green" label={busy() ? "Applying…" : "Done"} focusable data-autofocus onClick={() => void done()} />}>
    <p>Press a button on each controller in the order players should join. Press any key to join with the keyboard.</p>
    <Show when={order.groups.length > 1}>
      <OptionStrip label="Joining" value={lesser() ?? ""} options={order.groups.map((group, index) => ({ value: index === 0 ? "" : group[0].target.group, label: group[0].target.group }))} onChange={value => order.setLesserGroup(value || null)} />
    </Show>
    <For each={slots()}>{(index, position) => <Row icon="gamepad" caption={`Player ${position() + 1}`} label={at(index)?.name ?? "Waiting"}>
      <Show when={at(index)?.battery?.level != null}><span>{at(index)!.battery!.level}%</span></Show>
    </Row>}</For>
    <For each={candidates()}>{candidate => <Row icon="gamepad" caption="Discovered" label={candidate.name}>
      <Show when={!candidate.pairing} fallback={<span>Pairing…</span>}><ActionButton tone="cyan" label="Connect" focusable onClick={() => void order.connect(candidate.id).catch(fail)} /></Show>
    </Row>}</For>
    <Show when={!ready() || discovering() || error()}><p>{error() || (ready() ? "Searching for controllers…" : "Preparing controllers…")}</p></Show>
  </Dialog>;
}
