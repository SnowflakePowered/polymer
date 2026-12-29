import { For, Show } from "solid-js";
import { useDiscSwitcher, usePauseLease, useSaveStateSlots } from "@polymer-fe/solid/game";
import type { SaveState, SaveStateStore } from "@polymer-fe/frontend";
import { SaveStateSlots } from "@polymer-fe/frontend/save-states";
import { useShell } from "../../app/shell";
import { ActionButton, Dialog } from "../../ui/controls";
import { ControllerOrderDialog } from "../ControllerOrderDialog";
import { Shaders } from "./Shaders";

function SaveStates(props: { store: SaveStateStore }) {
  const shell = useShell();
  const { slots, pending, run } = useSaveStateSlots(props.store, shell.fail);
  const when = (entry: SaveState) => entry.createdAt.toLocaleString([], { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
  return <Dialog open title="Save states" class="sk-states" onClose={() => shell.update(state => { state.menu = "pause"; })}
    buttons={<ActionButton action="back" tone="red" label="Close" focusable onClick={() => shell.update(state => { state.menu = "pause"; })} />}>
    <p>Save states are lost when the game closes.</p>
    <For keyed={false} each={slots()}>{item => <div class="sk-state">
      <div class="sk-state-thumb"><Show when={item().entry && SaveStateSlots.screenshot(item().entry!)} fallback={<span>{item().entry ? "No preview" : "Empty"}</span>}>{url => <img src={url()} alt="" />}</Show></div>
      <div class="sk-state-text"><span>{item().entry?.label ?? `Slot ${item().slot + 1}`}</span><small>{pending() === item().slot ? "Working…" : item().entry ? when(item().entry!) : "No save"}</small></div>
      <ActionButton tone="cyan" icon="save" label={item().entry ? "Overwrite" : "Save"} focusable data-autofocus={item().slot === 0} onClick={() => run(item().slot, () => SaveStateSlots.save(props.store, item().slot))} />
      <Show when={item().entry}><ActionButton tone="green" label="Load" focusable onClick={() => run(item().slot, () => props.store.restore(item().slot).then(() => shell.update(state => { state.menu = null; })))} /></Show>
    </div>}</For>
  </Dialog>;
}

export function PauseMenu() {
  const shell = useShell();
  const menu = () => shell.state.launch ? shell.state.menu : null;
  usePauseLease(shell.pauses, () => shell.state.launch, menu);
  const close = () => shell.update(state => { state.menu = null; });
  const title = () => shell.state.games.find(entry => entry.path === shell.state.draft?.path)?.name ?? shell.state.draft?.name ?? "Paused";
  const volume = (step: number) => shell.setVolume(Math.max(0, Math.min(1, Math.round((shell.state.audio.volume + step) * 10) / 10)));
  const disc = useDiscSwitcher(() => shell.state.launch, shell.fail);
  return <>
    <Dialog open={menu() === "pause"} title={title()} onClose={close} onAction={action => {
      if (action.type !== "move" || (action.direction !== "left" && action.direction !== "right")) return false;
      volume(action.direction === "left" ? -0.1 : 0.1);
      return true;
    }}>
      <ActionButton icon="play" tone="green" label="Resume" focusable data-autofocus onClick={close} />
      <Show when={shell.state.launch?.saveStates}><ActionButton icon="save" tone="cyan" label="Save states" focusable onClick={() => shell.update(state => { state.menu = "states"; })} /></Show>
      <Show when={disc.canChange()}><ActionButton tone="yellow" label={`Disc ${disc.current() + 1} of ${disc.discs().length}`} focusable onClick={disc.next} /></Show>
      <ActionButton icon="gamepad" tone="white" label="Controller order" focusable onClick={() => shell.update(state => { state.menu = "order"; })} />
      <ActionButton icon="palette" tone="white" label="Shaders" focusable onClick={() => shell.update(state => { state.menu = "shaders"; })} />
      <ActionButton icon="volume" tone="white" label={`Volume ${Math.round(shell.state.audio.volume * 100)}%`} focusable onClick={() => volume(shell.state.audio.volume >= 1 ? -1 : 0.1)} />
      <Show when={shell.state.launch?.resumable}><ActionButton icon="pause" tone="yellow" label="Suspend game" focusable onClick={() => shell.exitGame(true)} /></Show>
      <ActionButton tone="red" label="Exit game" focusable onClick={() => shell.update(state => { state.menu = "exit"; })} />
    </Dialog>
    <Show when={menu() === "states" && shell.state.launch?.saveStates} keyed>{store => <SaveStates store={store} />}</Show>
    <Show when={menu() === "shaders"}><Shaders /></Show>
    <Show when={menu() === "order" && shell.state.launch}>{launch => <ControllerOrderDialog mappings={launch().request.controllerTopology.mappings} onDone={() => shell.update(state => { state.menu = "pause"; })} />}</Show>
    <Dialog open={menu() === "exit"} title="Exit game?" onClose={() => shell.update(state => { state.menu = "pause"; })} buttons={<>
      <ActionButton action="back" tone="red" label="Cancel" focusable onClick={() => shell.update(state => { state.menu = "pause"; })} />
      <ActionButton tone="green" label="OK!" focusable data-autofocus onClick={() => shell.exitGame()} />
    </>}><p>Unsaved progress will be lost.</p></Dialog>
  </>;
}
