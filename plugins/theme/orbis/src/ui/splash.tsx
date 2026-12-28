import { Show } from "solid-js";
import { createResource } from "@polymer-fe/solid/state";
import { useShell } from "../app/shell";
import { ANDROID } from "../app/platform";
import { Motion, Presence } from "solid-motion";
import { Busy } from "./busy";
import { BubbleFace, gameImage } from "./bubble";
import { Dialog, Icon, Progress } from "./controls";

const DOWNLOAD_TITLE = { preparing: "Preparing emulator…", downloading: ANDROID ? "Downloading APK…" : "Downloading emulator…", extracting: "Extracting emulator…" };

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
          <Progress value={determinate() ? percent() / 100 : null} />
        </div>
        <Show when={determinate()} fallback={<Busy />}><span class="ob-percent">{percent()}%</span></Show>
      </div>
    </Dialog>;
  }}</Show>;
}

/** The game's artwork over the whole screen from the moment it is started until its first picture. */
export function Splash() {
  const shell = useShell();
  return <Presence><Show when={shell.state.splash} keyed>{splash => {
    const [showcase] = createResource(() => splash.path, path => shell.library.showcase(path).catch(() => undefined));
    const game = () => shell.game(splash.path);
    const cover = () => gameImage(game()) ?? showcase()?.cover;
    return <Motion.div class="ob-splash" initial={{ opacity: 0 }} animate={{ opacity: 1 }} transition={{ duration: 0.32, ease: "linear" }}
      exit={{ opacity: 0, transition: { duration: 0.42, ease: "linear" } }}>
      <Show when={showcase()?.background} fallback={<Show when={cover()}>{src => <img class="ob-splash-blur" src={src()} alt="" />}</Show>}>{src => <img class="ob-splash-back" src={src()} alt="" />}</Show>
      <div class="ob-splash-shade" />
      <div class="ob-splash-title">
        <Show when={showcase()?.logo} fallback={<><Show when={game()}><div class="ob-splash-bubble"><BubbleFace item={splash.path} /></div></Show><h1>{splash.name}</h1></>}>{src => <img src={src()} alt={splash.name} />}</Show>
        <Show when={!shell.download()}><Busy large /></Show>
      </div>
    </Motion.div>;
  }}</Show></Presence>;
}
