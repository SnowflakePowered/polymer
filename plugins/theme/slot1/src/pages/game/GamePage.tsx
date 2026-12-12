import { For, Show, createEffect, createMemo, onCleanup } from "solid-js";
import { unwrap } from "solid-js/store";
import type { LaunchInstance } from "@polymer-fe/frontend";
import { DUAL_SCREEN_PLATFORMS } from "@polymer-fe/frontend/launch";
import { useShell } from "../../app/shell";
import { useInputScope } from "@polymer-fe/solid/navigation";
import { PauseMenu } from "./PauseMenu";
import { TextInputPrompt } from "./Keyboard";

export function GamePage() {
  const shell = useShell();
  const elements = new Map<number, HTMLElement>();
  const surfaces = createMemo(() => shell.state.request?.surfaces ?? shell.state.launch?.request.surfaces ?? []);
  const dualScreen = () => DUAL_SCREEN_PLATFORMS.includes(shell.state.draft?.platform ?? "");
  let sequence = 0, bound = -1, unbind = () => {};
  onCleanup(() => { sequence++; unbind(); });

  const bind = (instance: LaunchInstance) => {
    if (bound === instance.id) return;
    unbind();
    bound = instance.id;
    unbind = shell.games.watch(instance, {
      ready: () => shell.started(instance),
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

  useInputScope(() => ({ root: document.body, handle: action => {
    if (!shell.state.launch || action.type !== "pause" && !(action.type === "back" && action.origin === "keyboard")) return false;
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
