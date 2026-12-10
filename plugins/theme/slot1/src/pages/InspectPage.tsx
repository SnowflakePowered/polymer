import { Show, createMemo } from "solid-js";
import { platformName, useShell } from "../app/shell";
import { ActionButton, OptionStrip, Page, Row } from "../ui/controls";
import { CartStage } from "../ui/cart";

export function InspectPage() {
  const shell = useShell();
  const draft = () => shell.state.draft;
  const game = createMemo(() => shell.state.games.find(entry => entry.path === draft()?.path));
  const model = () => CartStage.model(draft()?.platform ?? "");
  const time = CartStage.clock();
  const label = CartStage.label(shell.library, () => game() ?? (draft() ? { path: draft()!.path } : undefined));
  const pose = createMemo(() => CartStage.pose(0, time()));
  const lastPlayed = () => { const at = draft() && shell.lastPlayed(draft()!.path); return at ? new Date(at).toLocaleString() : "Never"; };
  const emulators = () => (draft()?.candidates ?? []).map(candidate => ({ value: candidate.id, label: candidate.id }));
  return <Page onAction={action => {
    if (action.type === "back") { shell.closeInspect(); return true; }
    if (action.type === "confirm") { void shell.launch(); return true; }
    return false;
  }}>
    <Show when={draft()}>{draft => <div class="sk-sheet">
      <div class="sk-inspect-cart">
        <model-viewer attr:src={model().src} attr:label-material={model().label} attr:label-src={label().src} attr:label-fit={label().fit} attr:field-of-view="20deg"
          attr:camera-orbit={pose().orbit} attr:orientation={pose().orientation} />
      </div>
      <section class="sk-panel sk-inspect-panel">
        <h2 class="sk-panel-title">Inspect</h2>
        <div class="sk-panel-scroll">
          <h1 class="sk-inspect-name">{game()?.name ?? draft().name}</h1>
          <Row icon="gamepad" caption="Platform" label={platformName(draft().platform)} />
          <OptionStrip label="Emulator" value={draft().selectedEmulator} options={emulators()} onChange={value => shell.selectEmulator(value)} />
          <Row icon="refresh" caption="Last played" label={lastPlayed()} />
          <Row icon="folder" caption="File" label={decodeURI(draft().path)} />
        </div>
        <div class="sk-panel-buttons">
          <ActionButton action="back" tone="red" label="Close" focusable onClick={() => shell.closeInspect()} />
          <div class="sk-spacer" />
          <ActionButton action="confirm" icon="play" tone="green" label="Play" focusable data-autofocus onClick={() => void shell.launch()} />
        </div>
      </section>
    </div>}</Show>
  </Page>;
}
