import { Show, createEffect, createSignal } from "solid-js";
import { createResource } from "@polymer-fe/solid/state";
import { useShell, type ShellState } from "../app/shell";
import { Glide } from "../home/motion";
import { Busy } from "./busy";
import { BubbleFace, gameImage } from "./bubble";
import { Dialog, Icon, Progress } from "./controls";

const FADE_IN_MS = 320, FADE_OUT_MS = 420;
const DOWNLOAD_TITLE = { preparing: "Preparing emulator…", downloading: "Downloading emulator…", extracting: "Extracting emulator…" };

export function DownloadDialog() {
  const shell = useShell();
  return <Show when={shell.download()}>{download => {
    const determinate = () => download().percent !== null;
    const percent = () => download().percent ?? 0;
    return <Dialog open class="ob-download" title={DOWNLOAD_TITLE[download().stage]} onAction={() => true} onClose={() => {}}>
      <div class="ob-row">
        <Show when={download().icon} fallback={<Icon name="gamepad" />}>{icon => <img class="ob-row-banner" src={icon()} alt="" />}</Show>
        <div class="ob-row-text">
          <span>{download().name}</span>
          <Show when={determinate()}><Progress value={percent() / 100} /></Show>
        </div>
        <Show when={determinate()} fallback={<Busy />}><span class="ob-percent">{percent()}%</span></Show>
      </div>
    </Dialog>;
  }}</Show>;
}

/** The game's artwork over the whole screen from the moment it is started until its first picture. */
export function Splash() {
  const shell = useShell();
  const fade = new Glide(0);
  const [shown, setShown] = createSignal<ShellState["splash"]>(null);
  createEffect(() => shell.state.splash && { ...shell.state.splash }, splash => {
    if (splash) { setShown(splash); fade.run(1, FADE_IN_MS); }
    else fade.run(0, FADE_OUT_MS, () => setShown(null));
  }, { defer: true });
  const [showcase] = createResource(() => shown()?.path, path => shell.library.showcase(path).catch(() => undefined));
  const cover = () => gameImage(shell.game(shown()?.path)) ?? showcase()?.cover;
  return <Show when={shown()}>{splash => <div class="ob-splash" style={{ opacity: fade.value().toFixed(3) }}>
    <Show when={showcase()?.background} fallback={<Show when={cover()}>{src => <img class="ob-splash-blur" src={src()} alt="" />}</Show>}>{src => <img class="ob-splash-back" src={src()} alt="" />}</Show>
    <div class="ob-splash-shade" />
    <div class="ob-splash-title">
      <Show when={showcase()?.logo} fallback={<><Show when={shell.game(splash().path)}><div class="ob-splash-bubble"><BubbleFace item={splash().path} /></div></Show><h1>{splash().name}</h1></>}>{src => <img src={src()} alt={splash().name} />}</Show>
      <Show when={!shell.download()}><Busy large /></Show>
    </div>
  </div>}</Show>;
}
