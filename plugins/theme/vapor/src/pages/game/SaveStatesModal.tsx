import { For, Show } from "solid-js";
import { usePauseLease, useSaveStateSlots } from "@polymer-fe/solid/game";
import type { SaveState, SaveStateStore } from "@polymer-fe/frontend";
import { SaveStateSlots } from "@polymer-fe/frontend/save-states";
import { useShell } from "../../app/shell";
import { Button, Modal } from "../../ui";

function SaveStates(props: { store: SaveStateStore; onDone(): void; onRestored(): void }) {
  const shell = useShell();
  const { slots, pending, run } = useSaveStateSlots(props.store, shell.fail);
  const when = (entry: SaveState) => entry.createdAt.toLocaleString([], { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
  return <Modal open class="vp-save-states" onClose={props.onDone} title="Save states" initialFocus={() => document.querySelector<HTMLElement>(".vp-save-state .vp-button")}
    buttons={<Button primary onClick={props.onDone}>Done</Button>}>
    <p class="vp-save-state-warning">⚠️ Save states are lost when the game is closed</p>
    <div class="vp-save-state-list">
      <For keyed={false} each={slots()}>{item =>
        <div class="vp-save-state" data-empty={!item().entry || undefined}>
          <div class="vp-save-state-thumb">
            <Show when={item().entry && SaveStateSlots.screenshot(item().entry!)} fallback={<span>{item().entry ? "No preview" : "Empty"}</span>}>{url => <img src={url()} alt="" />}</Show>
          </div>
          <div class="vp-save-state-info">
            <span class="vp-save-state-name">{item().entry?.label ?? `Slot ${item().slot + 1}`}</span>
            <small>{pending() === item().slot ? "Working…" : item().entry ? when(item().entry!) : "No save in this slot"}</small>
          </div>
          <div class="vp-save-state-actions">
            <Button onClick={() => run(item().slot, () => SaveStateSlots.save(props.store, item().slot))}>{item().entry ? "Overwrite" : "Save"}</Button>
            <Button primary disabled={!item().entry} onClick={() => run(item().slot, () => props.store.restore(item().slot).then(props.onRestored))}>Load</Button>
          </div>
        </div>
      }</For>
    </div>
  </Modal>;
}

export function SaveStatesModal() {
  const shell = useShell();
  const store = () => shell.state.menu === "states" ? shell.state.launch?.saveStates : null;
  usePauseLease(shell.pauses, () => shell.state.launch, store);
  return <Show when={store()} keyed>{current => <SaveStates store={current} onDone={() => shell.update(state => { state.menu = "quick"; })} onRestored={() => shell.update(state => { state.menu = null; })} />}</Show>;
}
