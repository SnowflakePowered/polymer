import { For, Show, createSignal, onCleanup, onMount } from "solid-js";
import type { ControllerMapping } from "@polymer-fe/frontend";
import { ControllerOrder } from "@polymer-fe/frontend/controller-order";
import { padIcon } from "@polymer-fe/controller-assets/icons";
import { Button, Icon, Sheet } from "../../ui/controls";

const NAVIGATION_KEYS = new Set(["Escape", "Enter", "Tab", " ", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Shift", "PageUp", "PageDown"]);
const DEFAULT_SLOTS = [0, 1, 2, 3];

export function OrderSheet(props: { mappings: readonly ControllerMapping[]; onDone(): void }) {
  const order = new ControllerOrder(window.Polymer.controllers, props.mappings);
  const [revision, setRevision] = createSignal(0);
  const [error, setError] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const read = <T,>(value: () => T) => () => { revision(); return value(); };
  const slots = read(() => order.groups.length ? order.slots : DEFAULT_SLOTS);
  const candidates = read(() => order.candidates), ready = read(() => !!order.session), lesser = read(() => order.lesserGroup);
  const availability = read(() => order.availability), discovering = read(() => order.discovering);
  const at = (index: number) => { revision(); return order.controllerAt(index); };
  const fail = (reason: unknown) => setError(reason instanceof Error ? reason.message : String(reason));
  const done = async () => {
    if (busy() || !ready()) return;
    setBusy(true);
    try { await order.commit(); props.onDone(); } catch (reason) { fail(reason); setBusy(false); }
  };
  let root!: HTMLDivElement;
  onMount(() => {
    const owner = root.ownerDocument;
    const changed = () => setRevision(value => value + 1);
    const failed = (event: Event) => fail((event as CustomEvent<unknown>).detail);
    const keyboard = (event: KeyboardEvent) => {
      if (window.Polymer.controllers.availability.keyboardMouse !== "available" || NAVIGATION_KEYS.has(event.key) || event.repeat || !order.session || order.players.some(player => player.controller?.id === "keyboardMouse")) return;
      void order.join({ kind: "keyboardMouse" }).catch(fail);
    };
    order.addEventListener("change", changed);
    order.addEventListener("error", failed);
    owner.addEventListener("keydown", keyboard);
    void order.start().catch(fail);
    onCleanup(() => {
      owner.removeEventListener("keydown", keyboard);
      order.removeEventListener("change", changed);
      order.removeEventListener("error", failed);
      order.dispose();
    });
  });
  return <Sheet open title="Controllers" class="gl-order" onClose={() => void done()} buttons={<>
    <div class="gl-order-status">
      <span data-unavailable={availability().edr === "unavailable" || undefined}>Bluetooth</span>
      <span data-unavailable={availability().ble === "unavailable" || undefined}>Bluetooth LE</span>
      <Show when={discovering()}><span>Searching…</span></Show>
      <Show when={!ready() && !error()}><span>Preparing…</span></Show>
    </div>
    <div class="gl-spacer" />
    <Button tone="prominent" label={busy() ? "Applying…" : "Done"} data-autofocus onClick={() => void done()} />
  </>}>
    <div ref={root}>
      <p class="gl-note">Press a button on each controller in the order players should join. Press any key to join with the keyboard.</p>
      <Show when={order.groups.length > 1}><div class="gl-order-groups">
        <For each={order.groups}>{(group, index) => {
          const name = group[0].target.group;
          return <Button label={name} pressed={(index() === 0 ? null : name) === lesser()} onClick={() => order.setLesserGroup(index() === 0 ? null : name)} />;
        }}</For>
      </div></Show>
      <div class="gl-order-slots" role="list" aria-label="Player order">
        <For each={slots()}>{(index, position) => <div class="gl-order-slot" role="listitem" data-connected={!!at(index) || undefined}>
          <small>Player {position() + 1}</small>
          <Show when={at(index)} fallback={<><Icon name="gamepad" class="gl-order-icon" /><span class="gl-order-name">Press a button</span></>}>{device => <>
            <Show when={device().id !== "keyboardMouse" && padIcon(device(), "colour")} fallback={<Icon name={device().id === "keyboardMouse" ? "keyboard" : "gamepad"} class="gl-order-icon" />}>{art => <div class="gl-order-art" innerHTML={art()} />}</Show>
            <span class="gl-order-name" title={device().name}>{device().name}</span>
            <Show when={device().battery?.level != null && device().battery}>{battery => <small>{battery().level}%{battery().charging ? " · Charging" : ""}</small>}</Show>
          </>}</Show>
        </div>}</For>
      </div>
      <Show when={candidates().length}>
        <h3 class="gl-order-heading">Nearby Controllers</h3>
        <For each={candidates()}>{candidate => <div class="gl-row">
          <Icon name="gamepad" />
          <div class="gl-row-text"><span>{candidate.name}</span></div>
          <div class="gl-row-actions"><Show when={candidate.pairing} fallback={<Button label="Connect" onClick={() => { if (!busy()) void order.connect(candidate.id).catch(fail); }} />}><span class="gl-value">Pairing…</span></Show></div>
        </div>}</For>
      </Show>
      <Show when={error()}><p class="gl-order-error" role="alert">{error()}</p></Show>
    </div>
  </Sheet>;
}
