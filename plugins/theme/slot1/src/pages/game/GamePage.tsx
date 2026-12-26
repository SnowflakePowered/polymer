import { For, Show, createMemo } from "solid-js";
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
  const elements = useGameSession({
    games: shell.games,
    request: () => shell.state.request,
    launch: () => shell.state.launch,
    launched: instance => shell.update("launch", instance),
    audio: state => shell.update("audio", state),
    failed: error => shell.finished(error instanceof Error ? error.message : String(error)),
    ready: instance => shell.started(instance),
    finished: error => shell.finished(error),
  });

  useInputScope(() => ({ root: document.body, handle: action => {
    if (!shell.state.launch || shell.state.phase.kind === "closing" || action.type !== "pause" && !(action.type === "back" && action.origin === "keyboard")) return false;
    shell.update("menu", (menu: string | null) => menu ? null : "pause");
    return true;
  } }));

  const register = (index: number) => (element: HTMLElement) => { element.setAttribute("src", String(index)); elements.set(index, element); };
  return <main class="sk-game">
    <Show when={dualScreen()} fallback={
      <For each={surfaces().length ? surfaces().slice(0, 1) : [{ index: 0 }]}>{surface =>
        <tracked-surface ref={register(surface.index)} src={String(surface.index)} class="sk-game-surface" data-index={String(surface.index)} />
      }</For>
    }>
      <section class="sk-dual">
        <tracked-surface-group class="sk-dual-frame">
          <tracked-surface ref={register(0)} src="0" data-index="0" attr:data-screen="top" />
          <tracked-surface ref={register(1)} src="1" data-index="1" attr:data-screen="bottom" />
        </tracked-surface-group>
      </section>
    </Show>
    <PauseMenu />
    <TextInputPrompt source={shell.state.launch} />
  </main>;
}
