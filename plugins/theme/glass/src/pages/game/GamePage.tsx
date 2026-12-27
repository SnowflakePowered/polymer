import { For, Show, createSignal, onCleanup, useContext } from "solid-js";
import { createResource } from "@polymer-fe/solid/state";
import type { HTMLTrackedSurfaceGroupElement, SaveState, SaveStateStore, ShaderPresetEntry } from "@polymer-fe/frontend";
import type { PlatformShader } from "@polymer-fe/frontend/shaders";
import { SaveStateSlots } from "@polymer-fe/frontend/save-states";
import { DUAL_SCREEN_PLATFORMS } from "@polymer-fe/frontend/launch";
import { useCurrentDisc, useGameSession, usePauseLease, useSaveStateSlots } from "@polymer-fe/solid/game";
import { useShell } from "../../app/shell";
import { useInputScope } from "../../ui/input";
import { Alert, Button, ControlGlass, Glass, MACOS, OverlayMount, Row, Sheet, Slider, TrafficLights, controlGlass, dragArea } from "../../ui/controls";
import { TextPrompt } from "./TextPrompt";
import { OrderSheet } from "../controls/OrderSheet";

const PEEK_MS = 1500;
const SHADER_RESULTS = 20;

function SaveStates(props: { store: SaveStateStore }) {
  const shell = useShell();
  const { slots, pending, run } = useSaveStateSlots(props.store, shell.fail);
  const when = (entry: SaveState) => entry.createdAt.toLocaleString([], { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
  const back = () => shell.update(state => { state.menu = "hud"; });
  return <Sheet open title="Save States" class="gl-states" onClose={back} buttons={<><div class="gl-spacer" /><Button label="Done" onClick={back} /></>}>
    <p class="gl-note">Save states are lost when the game closes.</p>
    <div class="gl-state-grid">
      <For keyed={false} each={slots()}>{item => <div class="gl-state">
        <div class="gl-state-thumb"><Show when={item().entry && SaveStateSlots.screenshot(item().entry!)} fallback={<span>{item().entry ? "No Preview" : "Empty"}</span>}>{url => <img src={url()} alt="" />}</Show></div>
        <span class="gl-state-title">{item().entry?.label ?? `Slot ${item().slot + 1}`}</span>
        <small>{pending() === item().slot ? "Working…" : item().entry ? when(item().entry!) : "No save"}</small>
        <div class="gl-state-buttons">
          <Button icon="save" label={item().entry ? "Overwrite" : "Save"} data-autofocus={item().slot === 0} onClick={() => run(item().slot, () => SaveStateSlots.save(props.store, item().slot))} />
          <Show when={item().entry}><Button tone="prominent" icon="play" iconColor="#ffffff" label="Load" onClick={() => run(item().slot, () => props.store.restore(item().slot).then(() => shell.update(state => { state.menu = null; })))} /></Show>
        </div>
      </div>}</For>
    </div>
  </Sheet>;
}

function Shaders() {
  const shell = useShell();
  const [query, setQuery] = createSignal("");
  const [results] = createResource(() => query().trim(), text => text ? window.Polymer.shaders.search(text, { limit: SHADER_RESULTS }) : [], { initialValue: [] });
  const update = (pending: Promise<PlatformShader>) => void pending.then(setting => shell.update(state => { Object.assign(state.shader, setting); }), shell.fail);
  const current = () => shell.state.shader.preset?.split("/").pop()?.replace(/\.slangp$/i, "");
  const enabled = () => shell.state.shader.enabled && !!shell.state.shader.preset;
  const back = () => shell.update(state => { state.menu = "hud"; });
  return <Sheet open title="Shader" class="gl-shaders" onClose={back} buttons={<><div class="gl-spacer" /><Button label="Done" onClick={back} /></>}>
    <Row label="Shader" caption={current() ?? "No shader selected"} icon="display">
      <Show when={shell.state.shader.preset}><Button label={enabled() ? "On" : "Off"} pressed={enabled()} onClick={() => update(shell.shaders.setEnabled(!enabled()))} /></Show>
    </Row>
    <label class="gl-search gl-shader-search" data-glass={controlGlass()}>
      <ControlGlass />
      <input type="search" placeholder="Find a shader: crt, lcd, bezel" value={query()} data-autofocus onInput={event => setQuery(event.currentTarget.value)} />
    </label>
    <div class="gl-shader-results">
      <For each={results()}>{(entry: ShaderPresetEntry) =>
        <button type="button" class="gl-line gl-shader-result" aria-current={shell.state.shader.preset === entry.relativePath ? "true" : undefined} onClick={() => update(shell.shaders.apply(entry))}>
          <span class="gl-line-name">{entry.name}</span><span class="gl-line-system">{entry.category}</span>
        </button>
      }</For>
    </div>
  </Sheet>;
}

function Hud(props: { modal: boolean }) {
  const shell = useShell();
  let root!: HTMLDivElement;
  const close = () => shell.update(state => { state.menu = null; });
  useInputScope(() => ({ root, enabled: props.modal, overlay: true, navigation: true, initialFocus: () => root.querySelector<HTMLElement>("[data-autofocus]"), handle: action => {
    if (action.type !== "back" && action.type !== "pause") return false;
    close();
    return true;
  } }));
  const volume = (step: number) => shell.setVolume(Math.max(0, Math.min(1, Math.round((shell.state.audio.volume + step) * 10) / 10)));
  const discs = () => shell.state.launch?.getLaunchSet() ?? [];
  const disc = useCurrentDisc(() => shell.state.launch);
  const nextDisc = () => { const launch = shell.state.launch!; void launch.changeDisc((disc() + 1) % discs().length).catch(shell.fail); };
  return <div ref={root} class="gl-hud gl-surface" role="toolbar" aria-label="Game controls">
    <Glass variant="clear" />
    <Button tone="bare" icon="power" iconColor="#ff453a" title="Stop Emulation" onClick={() => shell.update(state => { state.menu = "exit"; })} />
    <Button tone="bare" icon={shell.state.paused ? "play" : "pause"} title={shell.state.paused ? "Resume" : "Pause"} data-autofocus onClick={() => shell.update(state => { state.paused = !shell.state.paused; })} />
    <Show when={shell.state.launch?.saveStates}><Button tone="bare" icon="save" title="Save States" onClick={() => shell.update(state => { state.menu = "states"; })} /></Show>
    <Button tone="bare" icon="display" title="Shader" onClick={() => shell.update(state => { state.menu = "shader"; })} />
    <Button tone="bare" icon="gamepad" title="Controllers" onClick={() => shell.update(state => { state.menu = "order"; })} />
    <Show when={discs().length > 1 && shell.state.launch?.canChangeDisc}>
      <Button tone="bare" icon="disc" title={`Disc ${disc() + 1} of ${discs().length}`} onClick={nextDisc} />
    </Show>
    <div class="gl-divider" />
    <Button tone="bare" icon="quieter" title="Volume Down" onClick={() => volume(-0.1)} />
    <Slider label="Volume" value={Math.round(shell.state.audio.volume * 100)} min={0} max={100} step={5} onChange={value => shell.setVolume(value / 100)} />
    <Button tone="bare" icon="louder" title="Volume Up" onClick={() => volume(0.1)} />
    <Show when={props.modal}><div class="gl-divider" /><Button tone="bare" icon="close" title="Hide Controls" onClick={close} /></Show>
  </div>;
}

export function GamePage() {
  const shell = useShell();
  const dualScreen = () => DUAL_SCREEN_PLATFORMS.includes(shell.state.draft?.platform ?? "");
  const [peek, setPeek] = createSignal(false);
  let frame: HTMLTrackedSurfaceGroupElement | undefined;
  let timer = 0;
  onCleanup(() => clearTimeout(timer));
  const { indices, register } = useGameSession({
    games: shell.games,
    request: () => shell.state.request,
    launch: () => shell.state.launch,
    launched: instance => shell.update(state => { state.launch = instance; }),
    audio: state => shell.update(draft => { Object.assign(draft.audio, state); }),
    failed: error => shell.finished(error instanceof Error ? error.message : String(error)),
    ready: instance => {
      shell.started(instance);
      const platform = instance.request.machine ?? shell.state.draft?.platform;
      if (platform) shell.shaders.start(platform, () => frame).then(setting => shell.update(state => { Object.assign(state.shader, setting); }), shell.fail);
    },
    finished: error => shell.finished(error),
  });
  usePauseLease(shell.pauses, () => shell.state.launch, () => shell.state.paused || shell.state.menu === "states" || shell.state.menu === "shader" || shell.state.menu === "order" || shell.state.menu === "exit");

  const body = useContext(OverlayMount) ?? document.body;
  useInputScope(() => ({ root: body, handle: action => {
    if (!shell.state.launch || shell.state.phase.kind === "closing" || action.type !== "pause" && !(action.type === "back" && action.origin === "keyboard")) return false;
    shell.update(state => { state.menu = state.menu ? null : "hud"; });
    return true;
  } }));

  const moved = () => {
    setPeek(true);
    clearTimeout(timer);
    timer = setTimeout(() => setPeek(false), PEEK_MS) as unknown as number;
  };
  return <main class="gl-game" onMouseMove={moved}>
    <Show when={dualScreen()} fallback={
      <For each={indices().slice(0, 1)}>{index =>
        <tracked-surface-group ref={frame} class="gl-game-frame">
          <tracked-surface ref={register(index)} src={String(index)} class="gl-game-surface" data-index={String(index)} />
        </tracked-surface-group>
      }</For>
    }>
      <section class="gl-dual">
        <tracked-surface-group ref={frame} class="gl-dual-frame">
          <tracked-surface ref={register(0)} src="0" data-index="0" data-screen="top" />
          <tracked-surface ref={register(1)} src="1" data-index="1" data-screen="bottom" />
        </tracked-surface-group>
      </section>
    </Show>
    <Show when={shell.state.launch && (peek() || shell.state.menu === "hud" || shell.state.paused)}>
      <Show when={shell.gameWindow()}>{opened => <header class="gl-game-titlebar" data-native-traffic={MACOS || undefined} {...dragArea(opened)}>
        <TrafficLights window={opened()} />
        <span class="gl-game-title">{shell.state.title ?? shell.state.draft?.name}</span>
      </header>}</Show>
      <Hud modal={shell.state.menu === "hud"} />
    </Show>
    <Show when={shell.state.menu === "states" && shell.state.launch?.saveStates} keyed>{store => <SaveStates store={store} />}</Show>
    <Show when={shell.state.menu === "shader" && shell.state.launch}><Shaders /></Show>
    <Show when={shell.state.menu === "order" && (shell.state.request ?? shell.state.launch?.request)} keyed>{request => <OrderSheet mappings={request.controllerTopology.mappings} onDone={() => shell.update(state => { state.menu = "hud"; })} />}</Show>
    <Alert open={shell.state.menu === "exit"} title="Stop Emulation?" message="Unsaved progress will be lost." onClose={() => shell.update(state => { state.menu = "hud"; })} actions={[
      ...(shell.state.launch?.resumable ? [{ label: "Suspend Game", onClick: () => shell.exitGame(true) }] : []),
      { label: "Stop", role: "destructive", onClick: () => shell.exitGame() },
      { label: "Cancel", role: "cancel", autofocus: true, onClick: () => shell.update(state => { state.menu = "hud"; }) },
    ]} />
    <TextPrompt />
  </main>;
}
