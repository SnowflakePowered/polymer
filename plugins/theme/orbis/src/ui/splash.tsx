import { For, Show, createEffect, createResource, createSignal, on } from "solid-js";
import { useShell, type ShellState } from "../app/shell";
import { Glide } from "../home/motion";
import { BubbleFace, gameImage } from "./bubble";

const FADE_IN_MS = 320, FADE_OUT_MS = 420;

export function Busy() {
  return <span class="ob-busy" aria-label="Loading"><For each={[0, 1, 2]}>{ball => <i class={`ob-ball-${ball}`} />}</For></span>;
}

/** The game's artwork over the whole screen from the moment it is started until its first picture. */
export function Splash() {
  const shell = useShell();
  const fade = new Glide(0);
  const [shown, setShown] = createSignal<ShellState["splash"]>(null);
  createEffect(on(() => shell.state.splash?.path, path => {
    if (path) { setShown({ ...shell.state.splash! }); fade.run(1, FADE_IN_MS); }
    else fade.run(0, FADE_OUT_MS, () => setShown(null));
  }, { defer: true }));
  const [showcase] = createResource(() => shown()?.path, path => shell.library.showcase(path).catch(() => undefined));
  const cover = () => gameImage(shell.game(shown()?.path)) ?? showcase()?.cover;
  return <Show when={shown()}>{splash => <div class="ob-splash" style={{ opacity: fade.value().toFixed(3) }}>
    <Show when={showcase()?.background} fallback={<Show when={cover()}>{src => <img class="ob-splash-blur" src={src()} alt="" />}</Show>}>{src => <img class="ob-splash-back" src={src()} alt="" />}</Show>
    <div class="ob-splash-shade" />
    <div class="ob-splash-title">
      <Show when={showcase()?.logo} fallback={<><Show when={shell.game(splash().path)}><div class="ob-splash-bubble"><BubbleFace item={splash().path} /></div></Show><h1>{splash().name}</h1></>}>{src => <img src={src()} alt={splash().name} />}</Show>
    </div>
    <Busy />
  </div>}</Show>;
}
