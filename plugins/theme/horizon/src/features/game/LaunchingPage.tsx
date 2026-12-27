import { Show, createMemo } from "solid-js";
import { createResource } from "@polymer-fe/solid/solid2";
import type { LaunchDownload } from "@polymer-fe/frontend/launch";
import type { LibraryShowcase } from "@polymer-fe/frontend/library-state";
import { BannerImage, Icon, Progress, Spinner } from "../../ui";
import { useShell } from "../../app/shell-context";
import "./LaunchingPage.css";

function DownloadProgress(props: { download: LaunchDownload }) {
  return <div class="horizon-launch-download">
    <div class="hz-dialog">
      <Show when={props.download.icon} fallback={<Icon name="gamepad" class="horizon-download-icon" />}>
        {icon => <BannerImage class="horizon-download-icon" src={icon()} />}
      </Show>
      <h1>{props.download.label}…</h1>
      <div class="horizon-download-meter" aria-live="off">
        <Spinner label={props.download.label} />
        <Progress label={props.download.label} completed={props.download.percent ?? undefined} total={100} />
        <span aria-hidden="true">{props.download.percent === null ? "" : `${props.download.percent}%`}</span>
      </div>
    </div>
  </div>;
}

export function LaunchingScreen() {
  const shell = useShell();
  const preparing = () => shell.model.launcher.kind === "detecting";
  const loading = () => preparing() || shell.model.launcher.kind === "launching" || shell.model.launcher.kind === "closing";
  const status = () => {
    const launcher = shell.model.launcher;
    if (launcher.kind === "closing") return launcher.resumable ? "Suspending game" : "Closing game";
    return preparing() ? "Preparing game" : "Launching game";
  };
  const path = createMemo(() => shell.model.launcher.kind === "detecting" ? shell.model.launcher.path : shell.model.draft?.path);
  const name = () => shell.model.draft?.name ?? ("name" in shell.model.launcher ? shell.model.launcher.name : "");
  const [art] = createResource(path, path => shell.showcase(path).catch(() => ({} as LibraryShowcase)));
  return <Show when={loading()}>
    <section class="horizon-launching" aria-live="polite">
      <Show when={art()?.background}>{image => <img class="horizon-launching-backdrop" src={image()} alt="" />}</Show>
      <Show when={shell.launchDownload()} fallback={<>
        <Show when={art()?.logo} fallback={<h1 class="horizon-launching-title">{name()}</h1>}>{logo => <img class="horizon-launching-logo" src={logo()} alt={name()} />}</Show>
        <span class="horizon-launching-spinner"><Spinner label={status()} /></span>
      </>}>{download => <DownloadProgress download={download()} />}</Show>
    </section>
  </Show>;
}
