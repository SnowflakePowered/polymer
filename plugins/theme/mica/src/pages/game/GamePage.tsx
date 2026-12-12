import { For, Show, createEffect, createMemo, createResource, createSignal, onCleanup } from "solid-js";
import { unwrap } from "solid-js/store";
import type { LaunchInstance } from "@polymer-fe/frontend";
import type { LibraryShowcase } from "@polymer-fe/frontend/library-state";
import type { ShaderTarget } from "@polymer-fe/frontend/shaders";
import { DUAL_SCREEN_PLATFORMS } from "@polymer-fe/frontend/launch";
import { useShell } from "../../app/shell";
import { Icon, Throbber, useInputScope } from "../../ui";
import { QuickAccess } from "./QuickAccess";
import "./game.css";

export function GamePage() {
  const shell = useShell();
  const elements = new Map<number, HTMLElement>();
  const surfaces = createMemo(() => shell.state.request?.surfaces ?? shell.state.launch?.request.surfaces ?? []);
  const dualScreen = () => DUAL_SCREEN_PLATFORMS.includes(shell.state.draft?.platform ?? "");
  let group: HTMLElement | undefined;
  const shaderTarget = () => (dualScreen() ? group : elements.get(surfaces()[0]?.index ?? 0)) as unknown as ShaderTarget | undefined;
  let sequence = 0, bound = -1, unbind = () => {};
  onCleanup(() => { sequence++; unbind(); });

  const bind = (instance: LaunchInstance) => {
    if (bound === instance.id) return;
    unbind();
    bound = instance.id;
    unbind = shell.games.watch(instance, {
      ready: () => {
        shell.started(instance);
        const platform = instance.request.machine ?? shell.state.draft?.platform;
        if (platform) shell.shaders.start(platform, shaderTarget).then(setting => shell.update("shader", setting), shell.fail);
      },
      audio: state => shell.update("audio", state),
      surfaces: () => {},
      finished: error => { shell.shaders.stop(); shell.finished(error); },
    });
  };
  createEffect(() => { if (shell.state.launch) bind(shell.state.launch); });
  createEffect(() => {
    const request = shell.state.request, current = ++sequence;
    if (!request || shell.state.launch) return;
    shell.games.start(unwrap(request), index => elements.get(index), () => current !== sequence || shell.state.request !== request)
      .then(instance => { if (instance) { shell.update("launch", instance); bind(instance); } }, error => shell.finished(error instanceof Error ? error.message : String(error)));
  });

  useInputScope(() => ({ root: document.body, handle: action => {
    if (!shell.state.launch || action.type !== "pause" && !(action.type === "back" && action.origin === "keyboard")) return false;
    shell.update("menu", (menu: string | null) => menu === "quick" ? null : "quick");
    return true;
  } }));

  const loading = () => shell.state.phase.kind !== "idle";
  const path = createMemo<string | undefined>(previous => shell.state.phase.kind === "preparing" ? shell.state.phase.path : shell.state.draft?.path ?? previous);
  const status = createMemo<string>(previous => { const phase = shell.state.phase; return phase.kind === "idle" ? previous ?? "" : `${phase.kind === "preparing" ? "Preparing" : "Launching"} ${phase.name}`; });
  const [art] = createResource(path, path => shell.library.showcase(path).catch(() => ({} as LibraryShowcase)));
  const [shown, setShown] = createSignal(loading());
  createEffect(() => {
    if (loading()) return setShown(true);
    const timer = setTimeout(() => setShown(false), 600);
    onCleanup(() => clearTimeout(timer));
  });

  const register = (index: number) => (element: HTMLElement) => { element.setAttribute("src", String(index)); elements.set(index, element); };
  return <main class="mc-game">
    <Show when={dualScreen()} fallback={<>
      <For each={surfaces().length ? surfaces().slice(0, 1) : [{ index: 0 }]}>{surface =>
        <tracked-surface ref={register(surface.index)} src={String(surface.index)} class="mc-game-surface" data-index={String(surface.index)} />
      }</For>
      <Show when={shell.state.secondScreen}>
        <For each={surfaces().slice(1)}>{surface =>
          <SurfaceWidget ref={register(surface.index)} index={surface.index} onClose={() => shell.update("secondScreen", false)} />
        }</For>
      </Show>
    </>}>
      <section class="mc-dual-screen">
        <tracked-surface-group ref={element => { group = element; }} class="mc-dual-screen-frame" attr:data-layout={shell.state.screenLayout}>
          <tracked-surface ref={register(0)} src="0" data-index="0" class="mc-dual-screen-surface" attr:data-screen="top" />
          <tracked-surface ref={register(1)} src="1" data-index="1" class="mc-dual-screen-surface" attr:data-screen="bottom" />
          <Show when={shell.state.screenLayout === "hybrid"}>
            <tracked-surface attr:src="0" class="mc-dual-screen-surface" attr:data-screen="mirror" />
          </Show>
        </tracked-surface-group>
      </section>
    </Show>
    <Show when={shown()}>
      <section class="mc-launching" data-leaving={!loading() || undefined} aria-live="polite">
        <Show when={art()?.background ?? art()?.cover}>{image => <img class="mc-launching-backdrop" src={image()} alt="" />}</Show>
        <div class="mc-launching-content">
          <Show when={art()?.cover}>{cover => <img class="mc-launching-cover" src={cover()} alt="" />}</Show>
          <Throbber /><p>{status()}</p>
        </div>
      </section>
    </Show>
    <QuickAccess />
  </main>;
}

function SurfaceWidget(props: { ref: (element: HTMLElement) => void; index: number; onClose: () => void }) {
  const [position, setPosition] = createSignal<{ x: number; y: number } | null>(null);
  let widget!: HTMLElement;
  const drag = (event: MouseEvent) => {
    if (event.button !== 0 || (event.target as Element).closest("button")) return;
    event.preventDefault();
    const bounds = widget.getBoundingClientRect(), parent = widget.parentElement!.getBoundingClientRect();
    const dx = event.clientX - bounds.left, dy = event.clientY - bounds.top;
    const move = (moved: MouseEvent) => setPosition({
      x: Math.min(Math.max(moved.clientX - dx - parent.left, 0), parent.width - bounds.width),
      y: Math.min(Math.max(moved.clientY - dy - parent.top, 0), parent.height - bounds.height),
    });
    const release = () => { window.removeEventListener("mousemove", move); window.removeEventListener("mouseup", release); };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", release);
  };
  return <section ref={widget} class="mc-widget" style={position() ? { left: `${position()!.x}px`, top: `${position()!.y}px`, right: "auto", bottom: "auto" } : undefined}>
    <header class="mc-widget-bar" onMouseDown={drag}>
      <span>Second screen</span>
      <button type="button" class="mc-widget-close" aria-label="Close" title="Close" onClick={() => props.onClose()}><Icon name="close" size={14} color="#ffffff" /></button>
    </header>
    <tracked-surface ref={props.ref} src={String(props.index)} class="mc-widget-surface" data-index={String(props.index)} />
  </section>;
}
