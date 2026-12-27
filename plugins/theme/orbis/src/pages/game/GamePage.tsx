import { For, Show } from "solid-js";
import type { HTMLTrackedSurfaceGroupElement } from "@polymer-fe/frontend";
import { DUAL_SCREEN_PLATFORMS } from "@polymer-fe/frontend/launch";
import { useGameSession } from "@polymer-fe/solid/game";
import { useShell } from "../../app/shell";
import { useInputScope } from "@polymer-fe/solid/navigation";
import { PauseMenu } from "./PauseMenu";
import { TextInputPrompt } from "./Keyboard";

export function GamePage() {
  const shell = useShell();
  const dualScreen = () => DUAL_SCREEN_PLATFORMS.includes(shell.state.draft?.platform ?? "");
  let frame: HTMLTrackedSurfaceGroupElement | undefined;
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

  useInputScope(() => ({ root: document.body, handle: action => {
    if (!shell.state.launch || action.type !== "pause" && !(action.type === "back" && action.origin === "keyboard")) return false;
    shell.update(state => { state.menu = state.menu ? null : "pause"; });
    return true;
  } }));

  return <main class="ob-game">
    <Show when={dualScreen()} fallback={
      <For each={indices()}>{(index, position) =>
        <Show when={position()} fallback={
          <tracked-surface-group ref={frame} class="ob-game-frame">
            <tracked-surface ref={register(index)} src={String(index)} class="ob-game-surface" data-index={String(index)} />
          </tracked-surface-group>
        }>
          <tracked-surface ref={register(index)} src={String(index)} class="ob-spare-surface" data-index={String(index)} />
        </Show>
      }</For>
    }>
      <section class="ob-dual">
        <tracked-surface-group ref={frame} class="ob-dual-frame">
          <tracked-surface ref={register(0)} src="0" data-index="0" data-screen="top" />
          <tracked-surface ref={register(1)} src="1" data-index="1" data-screen="bottom" />
        </tracked-surface-group>
      </section>
    </Show>
    <PauseMenu />
    <TextInputPrompt source={shell.state.launch} />
  </main>;
}
