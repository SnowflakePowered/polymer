import { Show, createMemo, createSignal, type ParentProps } from "solid-js";
import { useMatch } from "@solidjs/router";
import { GameLauncher } from "@polymer-fe/frontend/launch";
import type { ShaderTarget } from "@polymer-fe/frontend/shaders";
import { useGameSession } from "@polymer-fe/solid/game";
import { useShell } from "../../app/shell-context";
import { DUAL_SCREEN_PLATFORMS } from "@polymer-fe/frontend/launch";
import { DUAL_SCREEN_LAYOUTS, DualScreenStage, type DualScreenLayout } from "./DualScreenStage";
import { SurfaceStage } from "./SurfaceStage";
import { LaunchingScreen } from "./LaunchingPage";
import { TextInputPrompt } from "./TextInputPrompt";
import "./GameLayout.css";

export function GameLayout(props: ParentProps) {
  const shell = useShell();
  const [revision, setRevision] = createSignal(0);
  const games = new GameLauncher(window.Polymer);
  let group: HTMLElement | undefined;
  const surfaces = createMemo(() => shell.model.surfaces.length ? shell.model.surfaces : [{ index: 0, rotation: 0 }]);
  const dualScreen = useMatch(() => "/game/:platform/*", { platform: DUAL_SCREEN_PLATFORMS });
  const layoutRoute = useMatch(() => "/game/:platform/:game/play/:layout", { layout: [...DUAL_SCREEN_LAYOUTS] });
  const layout = () => (layoutRoute()?.params.layout ?? "stacked") as DualScreenLayout;
  const shaderTarget = () => (dualScreen() ? group : elements.get(surfaces()[0].index)) as unknown as ShaderTarget | undefined;
  const register = (index: number, element: HTMLElement) => {
    element.setAttribute("src", String(index));
    element.setAttribute("data-index", String(index));
    elements.set(index, element);
  };

  const finish = (message?: string) => {
    shell.shaders.stop();
    if (message) shell.setModel(state => { state.error = message; });
    shell.setModel(state => {
      state.request = null;
      state.launch = null;
      state.surfaces = [];
      state.pauseOpen = false;
      state.gamepadOpen = false;
      state.launcher = { kind: "idle" };
    });
    shell.navigate("/", true);
  };
  const { elements } = useGameSession({
    games,
    request: () => shell.model.request,
    launch: () => shell.model.launch,
    launched: instance => shell.setModel(state => { state.launch = instance; }),
    ready: () => {
      shell.setModel(state => {
        state.launcher = { kind: "idle" };
        state.error = "";
      });
      shell.rememberGame();
      shell.navigate(shell.gamePath("play"), true);
      const platform = shell.model.request?.machine ?? shell.model.draft?.platform;
      if (platform) shell.shaders.start(platform, shaderTarget).then(setting => shell.setModel(state => { Object.assign(state.shader, setting); }), error => console.error("Failed to apply shader", error));
    },
    audio: state => shell.setModel(draft => { Object.assign(draft.audio, state); }),
    surfaces: () => setRevision((value) => value + 1),
    finished: finish,
    failed: error => {
      shell.setModel(state => {
        state.request = null;
        state.launcher = { kind: "idle" };
        state.error = error instanceof Error ? error.message : String(error);
      });
      shell.navigate("/", true);
    },
  });

  return <main class="horizon-game-layout">
    <Show when={dualScreen()} fallback={<SurfaceStage surfaces={surfaces()} revision={revision()} register={register} find={(index) => elements.get(index)} />}>
      <DualScreenStage layout={layout()} register={register} registerGroup={element => { group = element; }} />
    </Show>
    {props.children}
    <Show when={shell.model.launch}>{launch => <TextInputPrompt source={launch()} />}</Show>
    <LaunchingScreen />
  </main>;
}
