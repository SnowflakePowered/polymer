import { For, Show, type ParentProps } from "solid-js";
import { useDiscSwitcher, usePauseLease, useSaveStateSlots } from "@polymer-fe/solid/game";
import type { SaveState, SaveStateStore } from "@polymer-fe/frontend";
import { SaveStateSlots } from "@polymer-fe/frontend/save-states";
import { INPUT_SIZE_PROMPT, PlatformShaders } from "@polymer-fe/frontend/shaders";
import { useShell } from "../../app/shell";
import { CloseButton, ActionButton, Dialog, Icon, Slider, type IconName } from "../../ui/controls";
import { gameImage } from "../../ui/bubble";
import { ControllerOrderDialog } from "../ControllerOrderDialog";
import { KeyboardPrompt } from "./Keyboard";
import { Shaders } from "./Shaders";

function QuickRow(props: ParentProps<{ icon: IconName; image?: string; label: string }>) {
  return <div class="ob-quick-row">
    <span class="ob-quick-icon"><Show when={props.image} fallback={<Icon name={props.icon} />}>{src => <img src={src()} alt="" />}</Show></span>
    <span class="ob-quick-label">{props.label}</span>
    {props.children}
  </div>;
}

function SaveStates(props: { store: SaveStateStore }) {
  const shell = useShell();
  const { slots, pending, run } = useSaveStateSlots(props.store, shell.fail);
  const when = (entry: SaveState) => entry.createdAt.toLocaleString([], { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
  return <Dialog open title="Save states" class="ob-quick ob-savedata" onClose={() => shell.update(state => { state.menu = "pause"; })}>
    <CloseButton onClick={() => shell.update(state => { state.menu = "pause"; })} />
    <p>Save states are lost when the game closes.</p>
    <For keyed={false} each={slots()}>{item => <div class="ob-state">
      <div class="ob-state-thumb"><Show when={item().entry && SaveStateSlots.screenshot(item().entry!)} fallback={<span>{item().entry ? "No preview" : "Empty"}</span>}>{url => <img src={url()} alt="" />}</Show></div>
      <div class="ob-state-text"><span>{item().entry?.label ?? `Slot ${item().slot + 1}`}</span><small>{pending() === item().slot ? "Working…" : item().entry ? when(item().entry!) : "No save"}</small></div>
      <ActionButton tone="cyan" icon="save" label={item().entry ? "Overwrite" : "Save"} focusable data-autofocus={item().slot === 0} onClick={() => run(item().slot, () => SaveStateSlots.save(props.store, item().slot))} />
      <Show when={item().entry}><ActionButton tone="green" label="Load" focusable onClick={() => run(item().slot, () => props.store.restore(item().slot).then(() => shell.update(state => { state.menu = null; })))} /></Show>
    </div>}</For>
  </Dialog>;
}

/** The menu over a paused game, laid out like the quick menu behind the PS button. */
export function PauseMenu() {
  const shell = useShell();
  const menu = () => shell.state.launch ? shell.state.menu : null;
  usePauseLease(shell.pauses, () => shell.state.launch, menu);
  const close = () => shell.update(state => { state.menu = null; });
  const game = () => shell.game(shell.state.draft?.path);
  const title = () => game()?.name ?? shell.state.draft?.name ?? "Paused";
  const disc = useDiscSwitcher(() => shell.state.launch, shell.fail);
  const shader = () => shell.state.shader;
  const showShaders = () => shell.update(state => { state.menu = "shaders"; });
  const showSizes = () => shell.update(state => { state.menu = "resolution"; });
  const back = () => shell.update(state => { state.menu = "pause"; });
  const sizes = () => shell.shaders.inputChoices(shader());
  const currentSize = () => PlatformShaders.inputKey(shader().inputSize);
  const chooseSize = (value: string) => {
    showShaders();
    void shell.shaders.selectInput(value).then(setting => shell.update(state => { state.shader = setting; }), shell.fail);
  };
  const toggleShader = () => void shell.shaders.setEnabled(!shader().enabled).then(setting => shell.update(state => { Object.assign(state.shader, setting); }), shell.fail);
  return <>
    <Dialog open={menu() === "pause"} title={title()} class="ob-quick" onClose={close}>
      <CloseButton onClick={close} />
      <h3 class="ob-quick-heading">Now playing</h3>
      <QuickRow icon="play" image={gameImage(game())} label={title()}><ActionButton tone="green" label="Resume" focusable data-autofocus onClick={close} /></QuickRow>
      <Show when={shell.state.launch?.saveStates}><QuickRow icon="save" label="Save states"><ActionButton label="Open" focusable onClick={() => shell.update(state => { state.menu = "states"; })} /></QuickRow></Show>
      <Show when={disc.canChange()}><QuickRow icon="disc" label={`Disc ${disc.current() + 1} of ${disc.discs().length}`}><ActionButton label={disc.changing() ? "Changing disc…" : "Next disc"} focusable onClick={disc.next} /></QuickRow></Show>
      <h3 class="ob-quick-heading">Game settings</h3>
      <QuickRow icon="volume" label="Volume"><Icon name="quiet" /><Slider label="Volume" value={shell.state.audio.volume} onChange={value => shell.setVolume(value)} /><Icon name="volume" /></QuickRow>
      <QuickRow icon="gamepad" label="Controller order"><ActionButton label="Change" focusable onClick={() => shell.update(state => { state.menu = "order"; })} /></QuickRow>
      <QuickRow icon="palette" label="Shaders"><ActionButton label="Open" focusable onClick={showShaders} /></QuickRow>
      <Show when={shell.state.launch?.resumable} fallback={<QuickRow icon="power" label="Close game"><ActionButton tone="red" label="Exit" focusable onClick={() => shell.update(state => { state.menu = "exit"; })} /></QuickRow>}>
        <div class="ob-quick-pair">
          <QuickRow icon="power" label="Close game"><ActionButton tone="green" label="Suspend" focusable onClick={() => shell.exitGame(true)} /></QuickRow>
          <div class="ob-quick-row"><ActionButton tone="red" label="Exit" focusable onClick={() => shell.update(state => { state.menu = "exit"; })} /></div>
        </div>
      </Show>
    </Dialog>
    <Show when={menu() === "states" && shell.state.launch?.saveStates} keyed>{store => <SaveStates store={store} />}</Show>
    <Dialog open={menu() === "shaders"} title="Shaders" class="ob-quick" onClose={back}>
      <CloseButton onClick={back} />
      <h3 class="ob-quick-heading">Shaders</h3>
      <QuickRow icon="palette" label={shader().preset ? PlatformShaders.presetName(shader().preset) : "Shader preset"}>
        <Show when={shader().preset}><ActionButton class="ob-quick-half" tone={shader().enabled ? "red" : "green"} label={shader().enabled ? "Turn off" : "Turn on"} focusable onClick={toggleShader} /></Show>
        <ActionButton class={shader().preset ? "ob-quick-half" : ""} label="Change" focusable data-autofocus onClick={() => shell.update(state => { state.menu = "preset"; })} />
      </QuickRow>
      <QuickRow icon="settings" label="Input resolution">
        <ActionButton label={sizes().find(item => item.value === currentSize())!.label} focusable onClick={showSizes} />
      </QuickRow>
    </Dialog>
    <Dialog open={menu() === "resolution"} title="Input resolution" class="ob-quick" onClose={showShaders}>
      <CloseButton onClick={showShaders} />
      <For each={sizes()}>{item =>
        <QuickRow icon={item.value === currentSize() ? "check" : "palette"} label={item.label}>
          <ActionButton label={item.value === currentSize() ? "Selected" : "Choose"} focusable data-autofocus={item.value === currentSize() || undefined}
            onClick={() => item.value === "custom" ? shell.update(state => { state.menu = "custom"; }) : chooseSize(item.value)} />
        </QuickRow>
      }</For>
    </Dialog>
    <Show when={menu() === "custom"}><KeyboardPrompt request={INPUT_SIZE_PROMPT}
      onFinish={(result, text) => result === "submit" ? chooseSize(text) : showSizes()} /></Show>
    <Show when={menu() === "preset"}><Shaders /></Show>
    <Show when={menu() === "order" && shell.state.launch}>{launch => <ControllerOrderDialog mappings={launch().request.controllerTopology.mappings} onDone={back} />}</Show>
    <Dialog open={menu() === "exit"} title="Exit game?" onClose={back} buttons={<>
      <ActionButton action="back" tone="red" label="Cancel" focusable onClick={() => shell.update(state => { state.menu = "pause"; })} />
      <ActionButton tone="green" label="Exit" focusable data-autofocus onClick={() => shell.exitGame()} />
    </>}><p>Unsaved progress will be lost.</p></Dialog>
  </>;
}
