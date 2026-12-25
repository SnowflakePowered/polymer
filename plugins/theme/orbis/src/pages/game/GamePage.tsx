import { For, Show, createMemo } from "solid-js";
import type { HTMLTrackedSurfaceGroupElement } from "@polymer-fe/frontend";
import { DUAL_SCREEN_PLATFORMS } from "@polymer-fe/frontend/launch";
import { useGameSession } from "@polymer-fe/solid/game";
import { useShell } from "../../app/shell";
import { useInputScope } from "@polymer-fe/solid/navigation";
import { PauseMenu } from "./PauseMenu";
import { TextInputPrompt } from "./Keyboard";

export function GamePage() {
  const shell = useShell();
  const surfaces = createMemo(() => shell.state.request?.surfaces ?? shell.state.launch?.request.surfaces ?? []);
  const dualScreen = () => DUAL_SCREEN_PLATFORMS.includes(shell.state.draft?.platform ?? "");
  let frame: HTMLTrackedSurfaceGroupElement | undefined;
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
      if (platform) shell.shaders.start(platform, () => frame).then(setting => shell.update("shader", setting), shell.fail);
    },
    finished: error => shell.finished(error),
  });

  useInputScope(() => ({ root: document.body, handle: action => {
    if (!shell.state.launch || action.type !== "pause" && !(action.type === "back" && action.origin === "keyboard")) return false;
    shell.update("menu", (menu: string | null) => menu ? null : "pause");
    return true;
  } }));

  const register = (index: number) => (element: HTMLElement) => { element.setAttribute("src", String(index)); elements.set(index, element); };
  return <main class="ob-game">
    <Show when={dualScreen()} fallback={
      <For each={surfaces().length ? surfaces() : [{ index: 0 }]}>{(surface, position) =>
        <Show when={position()} fallback={
          <tracked-surface-group ref={frame} class="ob-game-frame">
            <tracked-surface ref={register(surface.index)} src={String(surface.index)} class="ob-game-surface" data-index={String(surface.index)} />
          </tracked-surface-group>
        }>
          <tracked-surface ref={register(surface.index)} src={String(surface.index)} class="ob-spare-surface" data-index={String(surface.index)} />
        </Show>
      }</For>
    }>
      <section class="ob-dual">
        <tracked-surface-group ref={frame} class="ob-dual-frame">
          <tracked-surface ref={register(0)} src="0" data-index="0" attr:data-screen="top" />
          <tracked-surface ref={register(1)} src="1" data-index="1" attr:data-screen="bottom" />
        </tracked-surface-group>
      </section>
    </Show>
    <PauseMenu />
    <TextInputPrompt source={shell.state.launch} />
  </main>;
}
