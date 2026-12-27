import { For, Show, createSignal } from "solid-js";
import { useSaveStateSlots } from "@polymer-fe/solid/game";
import type { SaveStateStore } from "@polymer-fe/frontend";
import { SaveStateSlots } from "@polymer-fe/frontend/save-states";
import "./SuspendPoints.css";

export function SuspendPoints(props: { store: SaveStateStore; mode: "load" | "save"; onRestored(): void }) {
  const [error, setError] = createSignal("");
  const { slots, pending, run: track } = useSaveStateSlots(props.store, reason => setError(reason instanceof Error ? reason.message : String(reason)));
  const run = (slot: number) => track(slot, () => {
    setError("");
    return props.mode === "save" ? SaveStateSlots.save(props.store, slot) : props.store.restore(slot).then(props.onRestored);
  });
  return <div class="horizon-suspend">
    <h2 class="horizon-suspend-heading">{props.mode === "save" ? "Create Suspend Point" : "Load Suspend Point"}</h2>
    <p class="horizon-suspend-warning">⚠️ Save states are lost when the game is closed</p>
    <Show when={error()}><p class="horizon-suspend-error" role="alert">{error()}</p></Show>
    <div class="horizon-suspend-slots" role="list">
      <For keyed={false} each={slots()}>{item =>
        <button type="button" role="listitem" class="horizon-suspend-slot" data-select-ring disabled={props.mode === "load" && !item().entry} aria-busy={pending() === item().slot ? "true" : undefined} onClick={() => void run(item().slot)}>
          <span class="horizon-suspend-thumb">
            <Show when={item().entry && SaveStateSlots.screenshot(item().entry!)} fallback={<span>{item().entry ? "No image." : "No data."}</span>}>{url => <img src={url()} alt="" />}</Show>
          </span>
          <span class="horizon-suspend-label">
            <span>{item().entry?.label ?? `Save slot ${item().slot + 1}`}</span>
            <Show when={pending() === item().slot} fallback={<Show when={item().entry}>{saved => <small>{saved().createdAt.toLocaleDateString()} - {saved().createdAt.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}</small>}</Show>}>
              <small>{props.mode === "save" ? "Saving…" : "Loading…"}</small>
            </Show>
          </span>
        </button>
      }</For>
    </div>
  </div>;
}
