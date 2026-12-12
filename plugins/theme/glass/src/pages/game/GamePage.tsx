import { For, Index, Show, createEffect, createMemo, createResource, createSignal, onCleanup, useContext } from "solid-js";
import { unwrap } from "solid-js/store";
import type { HTMLTrackedSurfaceGroupElement, LaunchInstance, SaveState, SaveStateStore, ShaderPresetEntry } from "@polymer-fe/frontend";
import type { PlatformShader } from "@polymer-fe/frontend/shaders";
import { SaveStateSlots } from "@polymer-fe/frontend/save-states";
import { DUAL_SCREEN_PLATFORMS } from "@polymer-fe/frontend/launch";
import { useShell } from "../../app/shell";
import { useInputScope } from "../../ui/input";
import { Alert, Button, Glass, OverlayMount, Row, Sheet, TrafficLights, dragArea } from "../../ui/controls";
import { TextPrompt } from "./TextPrompt";

const PEEK_MS = 1500;
const SHADER_RESULTS = 20;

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
  const back = () => shell.update("menu", "hud");
  return <Sheet open title="Save States" class="gl-states" onClose={back} buttons={<><div class="gl-spacer" /><Button action="back" label="Done" onClick={back} /></>}>
    <p class="gl-note">Save states are lost when the game closes.</p>
    <div class="gl-state-grid">
      <Index each={slots()}>{item => <div class="gl-state">
        <div class="gl-state-thumb"><Show when={item().entry && SaveStateSlots.screenshot(item().entry!)} fallback={<span>{item().entry ? "No Preview" : "Empty"}</span>}>{url => <img src={url()} alt="" />}</Show></div>
        <span class="gl-state-title">{item().entry?.label ?? `Slot ${item().slot + 1}`}</span>
        <small>{pending() === item().slot ? "Working…" : item().entry ? when(item().entry!) : "No save"}</small>
        <div class="gl-state-buttons">
          <Button icon="save" label={item().entry ? "Overwrite" : "Save"} data-autofocus={item().slot === 0} onClick={() => run(item().slot, () => SaveStateSlots.save(props.store, item().slot))} />
          <Show when={item().entry}><Button tone="prominent" icon="play" iconColor="#ffffff" label="Load" onClick={() => run(item().slot, () => props.store.restore(item().slot).then(() => shell.update("menu", null)))} /></Show>
        </div>
      </div>}</Index>
    </div>
  </Sheet>;
}

function Shaders() {
  const shell = useShell();
  const [query, setQuery] = createSignal("");
  const [results] = createResource(() => query().trim(), text => text ? window.Polymer.shaders.search(text, { limit: SHADER_RESULTS }) : [], { initialValue: [] });
  const update = (pending: Promise<PlatformShader>) => void pending.then(setting => shell.update("shader", setting), shell.fail);
  const current = () => shell.state.shader.preset?.split("/").pop()?.replace(/\.slangp$/i, "");
  const enabled = () => shell.state.shader.enabled && !!shell.state.shader.preset;
  const back = () => shell.update("menu", "hud");
  return <Sheet open title="Shader" class="gl-shaders" onClose={back} buttons={<><div class="gl-spacer" /><Button action="back" label="Done" onClick={back} /></>}>
    <Row label="Shader" caption={current() ?? "No shader selected"} icon="display">
      <Show when={shell.state.shader.preset}><Button label={enabled() ? "On" : "Off"} pressed={enabled()} onClick={() => update(shell.shaders.setEnabled(!enabled()))} /></Show>
    </Row>
    <label class="gl-search gl-shader-search">
      <input type="search" placeholder="Find a shader: crt, lcd, bezel" value={query()} data-autofocus onInput={event => setQuery(event.currentTarget.value)} />
    </label>
    <div class="gl-shader-results">
      <For each={results()}>{(entry: ShaderPresetEntry) =>
        <button type="button" class="gl-line gl-shader-result" aria-current={shell.state.shader.preset === entry.relativePath || undefined} onClick={() => update(shell.shaders.apply(entry))}>
          <span class="gl-line-name">{entry.name}</span><span class="gl-line-system">{entry.category}</span>
        </button>
      }</For>
    </div>
  </Sheet>;
}

function Hud(props: { modal: boolean }) {
  const shell = useShell();
  let root!: HTMLDivElement;
  const close = () => shell.update("menu", null);
  useInputScope(() => ({ root, enabled: props.modal, overlay: true, navigation: true, initialFocus: () => root.querySelector<HTMLElement>("[data-autofocus]"), handle: action => {
    if (action.type !== "back" && action.type !== "pause") return false;
    close();
    return true;
  } }));
  const volume = (step: number) => shell.setVolume(Math.max(0, Math.min(1, Math.round((shell.state.audio.volume + step) * 10) / 10)));
  const discs = () => shell.state.launch?.getLaunchSet() ?? [];
  const nextDisc = () => { const launch = shell.state.launch!; void launch.changeDisc((launch.currentDiscIndex + 1) % discs().length).catch(shell.fail); };
  return <div ref={root} class="gl-hud gl-surface" role="toolbar" aria-label="Game controls">
    <Glass variant="clear" />
    <Button tone="bare" icon="power" iconColor="#ff453a" title="Stop Emulation" onClick={() => shell.update("menu", "exit")} />
    <Button tone="bare" icon={shell.state.paused ? "play" : "pause"} title={shell.state.paused ? "Resume" : "Pause"} data-autofocus onClick={() => shell.update("paused", !shell.state.paused)} />
    <Show when={shell.state.launch?.saveStates}><Button tone="bare" icon="save" title="Save States" onClick={() => shell.update("menu", "states")} /></Show>
    <Button tone="bare" icon="display" title="Shader" onClick={() => shell.update("menu", "shader")} />
    <Show when={discs().length > 1 && shell.state.launch?.canChangeDisc}>
      <Button tone="bare" icon="disc" title={`Disc ${(shell.state.launch?.currentDiscIndex ?? 0) + 1} of ${discs().length}`} onClick={nextDisc} />
    </Show>
    <div class="gl-divider" />
    <Button tone="bare" icon="quieter" title="Volume Down" onClick={() => volume(-0.1)} />
    <div class="gl-volume"><div class="gl-volume-fill" style={{ width: `${Math.round(shell.state.audio.volume * 100)}%` }} /></div>
    <Button tone="bare" icon="louder" title="Volume Up" onClick={() => volume(0.1)} />
    <Show when={props.modal}><div class="gl-divider" /><Button tone="bare" icon="close" title="Hide Controls" onClick={close} /></Show>
  </div>;
}

export function GamePage() {
  const shell = useShell();
  const elements = new Map<number, HTMLElement>();
  const surfaces = createMemo(() => shell.state.request?.surfaces ?? shell.state.launch?.request.surfaces ?? []);
  const dualScreen = () => DUAL_SCREEN_PLATFORMS.includes(shell.state.draft?.platform ?? "");
  const [peek, setPeek] = createSignal(false);
  let frame: HTMLTrackedSurfaceGroupElement | undefined;
  let sequence = 0, bound = -1, unbind = () => {}, timer = 0;
  onCleanup(() => { sequence++; unbind(); clearTimeout(timer); });

  const bind = (instance: LaunchInstance) => {
    if (bound === instance.id) return;
    unbind();
    bound = instance.id;
    unbind = shell.games.watch(instance, {
      ready: () => {
        shell.started(instance);
        const platform = instance.request.machine ?? shell.state.draft?.platform;
        if (platform) shell.shaders.start(platform, () => frame).then(setting => shell.update("shader", setting), shell.fail);
      },
      audio: state => shell.update("audio", state),
      surfaces: () => {},
      finished: error => shell.finished(error),
    });
  };
  createEffect(() => { if (shell.state.launch) bind(shell.state.launch); });
  createEffect(() => {
    const request = shell.state.request, current = ++sequence;
    if (!request || shell.state.launch) return;
    shell.games.start(unwrap(request), index => elements.get(index), () => current !== sequence || shell.state.request !== request)
      .then(instance => { if (instance) { shell.update("launch", instance); bind(instance); } }, error => shell.finished(error instanceof Error ? error.message : String(error)));
  });
  createEffect(() => {
    const launch = shell.state.launch;
    if (!launch || !(shell.state.paused || shell.state.menu === "states" || shell.state.menu === "shader" || shell.state.menu === "exit")) return;
    const release = shell.pauses.acquire(launch);
    onCleanup(() => void release().catch(error => console.error("Failed to resume emulator", error)));
  });

  const body = useContext(OverlayMount) ?? document.body;
  useInputScope(() => ({ root: body, handle: action => {
    if (!shell.state.launch || action.type !== "pause" && !(action.type === "back" && action.origin === "keyboard")) return false;
    shell.update("menu", (menu: string | null) => menu ? null : "hud");
    return true;
  } }));

  const moved = () => {
    setPeek(true);
    clearTimeout(timer);
    timer = setTimeout(() => setPeek(false), PEEK_MS) as unknown as number;
  };
  const register = (index: number) => (element: HTMLElement) => { element.setAttribute("src", String(index)); elements.set(index, element); };
  return <main class="gl-game" onMouseMove={moved}>
    <Show when={dualScreen()} fallback={
      <For each={surfaces().length ? surfaces().slice(0, 1) : [{ index: 0 }]}>{surface =>
        <tracked-surface-group ref={frame} class="gl-game-frame">
          <tracked-surface ref={register(surface.index)} src={String(surface.index)} class="gl-game-surface" data-index={String(surface.index)} />
        </tracked-surface-group>
      }</For>
    }>
      <section class="gl-dual">
        <tracked-surface-group ref={frame} class="gl-dual-frame">
          <tracked-surface ref={register(0)} src="0" data-index="0" attr:data-screen="top" />
          <tracked-surface ref={register(1)} src="1" data-index="1" attr:data-screen="bottom" />
        </tracked-surface-group>
      </section>
    </Show>
    <Show when={shell.state.launch && (peek() || shell.state.menu === "hud" || shell.state.paused)}>
      <Show when={shell.gameWindow()}>{opened => <header class="gl-game-titlebar" {...dragArea(opened)}>
        <TrafficLights window={opened()} />
        <span class="gl-game-title">{shell.state.title ?? shell.state.draft?.name}</span>
      </header>}</Show>
      <Hud modal={shell.state.menu === "hud"} />
    </Show>
    <Show when={shell.state.menu === "states" && shell.state.launch?.saveStates} keyed>{store => <SaveStates store={store} />}</Show>
    <Show when={shell.state.menu === "shader" && shell.state.launch}><Shaders /></Show>
    <Alert open={shell.state.menu === "exit"} title="Stop Emulation?" message="Unsaved progress will be lost." onClose={() => shell.update("menu", "hud")} actions={[
      { label: "Stop", role: "destructive", onClick: () => shell.exitGame() },
      { label: "Cancel", role: "cancel", autofocus: true, onClick: () => shell.update("menu", "hud") },
    ]} />
    <TextPrompt />
  </main>;
}
