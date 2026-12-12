import { Index, Show, createEffect, createSignal, onCleanup } from "solid-js";
import type { SaveState, SaveStateStore } from "@polymer-fe/frontend";
import { SaveStateSlots } from "@polymer-fe/frontend/save-states";
import { useShell } from "../../app/shell";
import { ActionButton, Dialog } from "../../ui/controls";
import { ControllerOrderDialog } from "../ControllerOrderDialog";

function SaveStates(props: { store: SaveStateStore }) {
  const shell = useShell();
  const [entries, setEntries] = createSignal(props.store.entries);
  const [pending, setPending] = createSignal<number | null>(null);
  const changed = (event: Event) => setEntries((event as CustomEvent<readonly SaveState[]>).detail);
  props.store.addEventListener("change", changed);
  onCleanup(() => props.store.removeEventListener("change", changed));
  const slots = () => { entries(); return SaveStateSlots.slots(props.store); };
  const run = (slot: number, task: () => Promise<unknown>) => {
    if (pending() !== null) return;
    setPending(slot);
    void task().catch(shell.fail).finally(() => setPending(null));
  };
  const when = (entry: SaveState) => entry.createdAt.toLocaleString([], { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
  return <Dialog open title="Save states" class="sk-states" onClose={() => shell.update("menu", "pause")}
    buttons={<ActionButton action="back" tone="red" label="Close" focusable onClick={() => shell.update("menu", "pause")} />}>
    <p>Save states are lost when the game closes.</p>
    <Index each={slots()}>{item => <div class="sk-state">
      <div class="sk-state-thumb"><Show when={item().entry && SaveStateSlots.screenshot(item().entry!)} fallback={<span>{item().entry ? "No preview" : "Empty"}</span>}>{url => <img src={url()} alt="" />}</Show></div>
      <div class="sk-state-text"><span>{item().entry?.label ?? `Slot ${item().slot + 1}`}</span><small>{pending() === item().slot ? "Working…" : item().entry ? when(item().entry!) : "No save"}</small></div>
      <ActionButton tone="cyan" icon="save" label={item().entry ? "Overwrite" : "Save"} focusable data-autofocus={item().slot === 0} onClick={() => run(item().slot, () => SaveStateSlots.save(props.store, item().slot))} />
      <Show when={item().entry}><ActionButton tone="green" label="Load" focusable onClick={() => run(item().slot, () => props.store.restore(item().slot).then(() => shell.update("menu", null)))} /></Show>
    </div>}</Index>
  </Dialog>;
}

export function PauseMenu() {
  const shell = useShell();
  const menu = () => shell.state.launch ? shell.state.menu : null;
  createEffect(() => {
    const launch = shell.state.launch;
    if (!launch || !menu()) return;
    const release = shell.pauses.acquire(launch);
    onCleanup(() => void release().catch(error => console.error("Failed to resume emulator", error)));
  });
  const close = () => shell.update("menu", null);
  const title = () => shell.state.games.find(entry => entry.path === shell.state.draft?.path)?.name ?? shell.state.draft?.name ?? "Paused";
  const volume = (step: number) => shell.setVolume(Math.max(0, Math.min(1, Math.round((shell.state.audio.volume + step) * 10) / 10)));
  const discs = () => shell.state.launch?.getLaunchSet() ?? [];
  const nextDisc = () => { const launch = shell.state.launch!; void launch.changeDisc((launch.currentDiscIndex + 1) % discs().length).catch(shell.fail); };
  return <>
    <Dialog open={menu() === "pause"} title={title()} onClose={close} onAction={action => {
      if (action.type !== "move" || (action.direction !== "left" && action.direction !== "right")) return false;
      volume(action.direction === "left" ? -0.1 : 0.1);
      return true;
    }}>
      <ActionButton icon="play" tone="green" label="Resume" focusable data-autofocus onClick={close} />
      <Show when={shell.state.launch?.saveStates}><ActionButton icon="save" tone="cyan" label="Save states" focusable onClick={() => shell.update("menu", "states")} /></Show>
      <Show when={discs().length > 1 && shell.state.launch?.canChangeDisc}><ActionButton tone="yellow" label={`Disc ${(shell.state.launch?.currentDiscIndex ?? 0) + 1} of ${discs().length}`} focusable onClick={nextDisc} /></Show>
      <ActionButton icon="gamepad" tone="white" label="Controller order" focusable onClick={() => shell.update("menu", "order")} />
      <ActionButton icon="volume" tone="white" label={`Volume ${Math.round(shell.state.audio.volume * 100)}%`} focusable onClick={() => volume(shell.state.audio.volume >= 1 ? -1 : 0.1)} />
      <ActionButton tone="red" label="Exit game" focusable onClick={() => shell.update("menu", "exit")} />
    </Dialog>
    <Show when={menu() === "states" && shell.state.launch?.saveStates} keyed>{store => <SaveStates store={store} />}</Show>
    <Show when={menu() === "order" && shell.state.launch}>{launch => <ControllerOrderDialog mappings={launch().request.controllerTopology.mappings} onDone={() => shell.update("menu", "pause")} />}</Show>
    <Dialog open={menu() === "exit"} title="Exit game?" onClose={() => shell.update("menu", "pause")} buttons={<>
      <ActionButton action="back" tone="red" label="Cancel" focusable onClick={() => shell.update("menu", "pause")} />
      <ActionButton tone="green" label="OK!" focusable data-autofocus onClick={() => shell.exitGame()} />
    </>}><p>Unsaved progress will be lost.</p></Dialog>
  </>;
}
