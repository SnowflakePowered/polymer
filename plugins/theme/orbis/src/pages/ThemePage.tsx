import { For, Show } from "solid-js";
import { useShell } from "../app/shell";
import type { CustomTheme } from "../app/themes";
import { ActionButton, Icon, LinkRow } from "../ui/controls";
import type { DetailProps } from "../ui/stack";

function DefaultPreview() {
  return <svg class="ob-theme-default" viewBox="0 0 226 128" aria-hidden="true">
    <path d="M0 87 Q45 103 110 77 T226 64 V128 H0Z" fill="#9cf" fill-opacity=".45" />
    <path d="M0 92 Q45 106 110 81 T226 65" fill="none" stroke="#fff" stroke-opacity=".55" />
    <For each={["#3076b8", "#82cd0c", "#5881d5", "#fda716", "#bd63c2", "#22a2cc", "#0373be", "#fc4278", "#62b511", "#0060c7"]}>{(fill, i) => {
      const x = i() < 3 ? 60 + i() * 53 : i() < 7 ? 33 + (i() - 3) * 53 : 60 + (i() - 7) * 53;
      const y = i() < 3 ? 24 : i() < 7 ? 62 : 100;
      return <g><circle cx={x} cy={y} r="14" fill={fill} stroke="#fff" stroke-opacity=".55" /><ellipse cx={x} cy={y - 6} rx="10" ry="6" fill="#fff" fill-opacity=".4" /></g>;
    }}</For>
  </svg>;
}

function Preview(props: { theme?: CustomTheme; onClose(): void }) {
  const { themes, fail } = useShell();
  return <div class="ob-theme-preview">
    <div>
      <Show when={props.theme?.start}>{src => <img src={src()} alt="Start screen" />}</Show>
      <Show when={props.theme?.preview ?? props.theme?.thumbnail} fallback={<DefaultPreview />}>{src => <img src={src()} alt="Home screen" />}</Show>
    </div>
    <ActionButton label="Apply" focusable onClick={() => void themes.apply(props.theme).then(props.onClose).catch(fail)} />
  </div>;
}

function Downloads(props: DetailProps) {
  const shell = useShell();
  const manage = async () => {
    await window.Polymer.plugin.manage(null, "orbis");
    props.onClose();
  };
  const install = async (folder: boolean) => {
    const source = folder ? await showDirectoryPicker() : (await showOpenFilePicker({
      types: [{ description: "PS Vita theme", accept: { "application/zip": [".zip"], "application/octet-stream": [".pkg"] } }],
    }))[0];
    if (!source) return;
    await window.Polymer.plugin.packages.import("orbis", source);
    props.onClose();
  };
  return <>
    <LinkRow icon="palette" label="Find themes on PSVT" onClick={() => void manage().catch(shell.fail)} />
    <LinkRow icon="folder" label="Import PKG or ZIP file" onClick={() => void install(false).catch(error => { if (error?.name !== "AbortError") shell.fail(error); })} />
    <LinkRow icon="folder" label="Import folder" onClick={() => void install(true).catch(error => { if (error?.name !== "AbortError") shell.fail(error); })} />
  </>;
}

export function ThemePage(props: DetailProps) {
  const { themes } = useShell();
  const preview = (theme?: CustomTheme) => props.onOpen({
    id: "preview", title: theme?.name ?? "Default", content: page => <Preview theme={theme} onClose={page.onClose} />,
  });
  const downloads = () => props.onOpen({
    id: "downloads", title: "Get Themes", content: page => <Downloads {...page} />,
  });
  return <div class="ob-themes" data-single-row={themes.available().length <= 1 ? "" : undefined}>
    <For each={[undefined, ...themes.available()]}>{theme =>
      <button type="button" class="ob-theme" aria-pressed={themes.active()?.id === theme?.id ? "true" : "false"} onClick={() => preview(theme)}>
        <span class="ob-theme-frame">
          <Show when={theme?.thumbnail} fallback={theme ? <Icon name="palette" /> : <DefaultPreview />}>{src => <img src={src()} alt="" />}</Show>
          <Show when={themes.active()?.id === theme?.id}><svg class="ob-theme-check" viewBox="0 0 88 72" aria-hidden="true"><path fill="white" d="M24 26L38 40Q54 22 74 11V26Q54 36 38 55L24 39Z" /></svg></Show>
        </span>
        <span>{theme?.name ?? "Default"}</span>
      </button>
    }</For>
    <button type="button" class="ob-theme" onClick={downloads}><span class="ob-theme-frame"><Icon name="folder" /></span><span>Get Themes</span></button>
  </div>;
}
