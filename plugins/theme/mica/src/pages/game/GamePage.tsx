import { For, Show, createTrackedEffect, createMemo, createSignal } from "solid-js";
import { createResource } from "@polymer-fe/solid/solid2";
import type { LibraryShowcase } from "@polymer-fe/frontend/library-state";
import type { ShaderTarget } from "@polymer-fe/frontend/shaders";
import { DUAL_SCREEN_PLATFORMS } from "@polymer-fe/frontend/launch";
import { useGameSession } from "@polymer-fe/solid/game";
import { useShell } from "../../app/shell";
import { Icon, ProgressBar, Throbber, useInputScope } from "../../ui";
import { QuickAccess } from "./QuickAccess";
import "./game.css";

export function GamePage() {
  const shell = useShell();
  const surfaces = createMemo(() => shell.state.request?.surfaces ?? shell.state.launch?.request.surfaces ?? []);
  const dualScreen = () => DUAL_SCREEN_PLATFORMS.includes(shell.state.draft?.platform ?? "");
  let group: HTMLElement | undefined;
  const shaderTarget = () => (dualScreen() ? group : elements.get(surfaces()[0]?.index ?? 0)) as unknown as ShaderTarget | undefined;
  const elements = useGameSession({
    games: shell.games,
    request: () => shell.state.request,
    launch: () => shell.state.launch,
    launched: instance => shell.update("launch", instance),
    audio: state => shell.update("audio", state),
    failed: error => shell.finished(error instanceof Error ? error.message : String(error)),
    ready: instance => {
      shell.started(instance);
      const platform = instance.request.machine ?? shell.state.draft?.platform;
      if (platform) shell.shaders.start(platform, shaderTarget).then(setting => shell.update("shader", setting), shell.fail);
    },
    finished: error => { shell.shaders.stop(); shell.finished(error); },
  });

  useInputScope(() => ({ root: document.body, handle: action => {
    if (!shell.state.launch || shell.state.phase.kind === "closing" || action.type !== "pause" && !(action.type === "back" && action.origin === "keyboard")) return false;
    shell.update("menu", (menu: string | null) => menu === "quick" ? null : "quick");
    return true;
  } }));

  const loading = () => shell.state.phase.kind !== "idle";
  const path = createMemo<string | undefined>(previous => shell.state.phase.kind === "preparing" ? shell.state.phase.path : shell.state.draft?.path ?? previous);
  const status = createMemo<string>(previous => { const phase = shell.state.phase; if (phase.kind === "idle") return previous ?? "";
    const verb = phase.kind === "preparing" ? "Preparing" : phase.kind === "launching" ? "Launching" : phase.resumable ? "Suspending" : "Closing";
    return `${verb} ${phase.name}`;
  });
  const [art] = createResource(path, path => shell.library.showcase(path).catch(() => ({} as LibraryShowcase)));
  const [shown, setShown] = createSignal(loading());
  createTrackedEffect(() => {
    if (loading()) { setShown(true); return; }
    const timer = setTimeout(() => setShown(false), 600);
    return () => clearTimeout(timer);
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
        <tracked-surface-group ref={element => { group = element; }} class="mc-dual-screen-frame" data-layout={shell.state.screenLayout}>
          <tracked-surface ref={register(0)} src="0" data-index="0" class="mc-dual-screen-surface" data-screen="top" />
          <tracked-surface ref={register(1)} src="1" data-index="1" class="mc-dual-screen-surface" data-screen="bottom" />
          <Show when={shell.state.screenLayout === "hybrid"}>
            <tracked-surface src="0" class="mc-dual-screen-surface" data-screen="mirror" />
          </Show>
        </tracked-surface-group>
      </section>
    </Show>
    <Show when={shown()}>
      <section class="mc-launching" data-leaving={!loading() || undefined} aria-live="polite">
        <Show when={art()?.background ?? art()?.cover}>{image => <img class="mc-launching-backdrop" src={image()} alt="" />}</Show>
        <div class="mc-launching-content">
          <Show when={art()?.cover}>{cover => <img class="mc-launching-cover" src={cover()} alt="" />}</Show>
          <Show when={shell.download()} fallback={<><Throbber /><p>{status()}</p></>}>{download =>
            <ProgressBar label={download().label} value={download().percent === null ? undefined : download().percent! / 100}
              detail={download().percent === null ? undefined : `${download().percent}%`} />
          }</Show>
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
