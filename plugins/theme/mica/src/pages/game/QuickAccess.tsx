import { Show, createMemo, createSignal } from "solid-js";
import { useDiscSwitcher, useDualScreen, usePauseLease } from "@polymer-fe/solid/game";
import { SCREEN_LAYOUTS, type ScreenLayout, useShell } from "../../app/shell";
import { Button, ConfirmModal, DropdownField, PanelSection, SidePanel, SliderField } from "../../ui";

export function QuickAccess() {
  const shell = useShell();
  const [confirm, setConfirm] = createSignal(false);
  const open = () => shell.state.menu === "quick" && !!shell.state.launch;
  usePauseLease(shell.pauses, () => shell.state.launch, open);
  const game = createMemo(() => shell.state.games.find(entry => entry.path === shell.state.draft?.path));
  const dualScreen = useDualScreen(() => shell.state.launch, () => shell.state.draft, () => shell.state.request);
  const disc = useDiscSwitcher(() => shell.state.launch, shell.fail);
  const close = () => shell.update(state => { state.menu = null; });
  return <>
    <SidePanel side="center" open={open()} onClose={close} class="mc-quick-access" onAction={action => { if (action.type !== "pause") return false; close(); return true; }}>
      <h2 class="mc-quick-access-title"><Show when={game()?.icon}>{icon => <img src={icon()} alt="" />}</Show><span>{game()?.name ?? shell.state.draft?.name ?? "Now playing"}</span></h2>
      <PanelSection title="Game">
        <Button primary data-autofocus onClick={close}>Resume game</Button>
        <Show when={shell.state.launch?.saveStates}><Button onClick={() => shell.update(state => { state.menu = "states"; })}>Save states</Button></Show>
        <Show when={!shell.state.secondScreen}><Button onClick={() => { shell.update(state => { state.secondScreen = true; }); close(); }}>Show second screen</Button></Show>
        <Button onClick={() => shell.update(state => { state.menu = "order"; })}>Controller order</Button>
        <Button onClick={() => shell.update(state => { state.menu = "shader"; })}>Shader</Button>
        <Show when={shell.state.launch?.resumable}><Button onClick={() => shell.exitGame(true)}>Suspend game</Button></Show>
        <Button danger onClick={() => setConfirm(true)}>Exit game</Button>
      </PanelSection>
      <Show when={dualScreen()}>
        <PanelSection title="Screens">
          <DropdownField label="Screen layout" bottomSeparator="none" value={shell.state.screenLayout} options={Object.entries(SCREEN_LAYOUTS).map(([value, label]) => ({ value, label }))}
            onChange={value => shell.update(state => { state.screenLayout = value as ScreenLayout; })} />
        </PanelSection>
      </Show>
      <PanelSection title="Audio">
        <SliderField label="Volume" bottomSeparator="none" value={Math.round(shell.state.audio.volume * 100)} step={5} format={value => `${value}%`} onChange={value => shell.setVolume(value / 100)} />
      </PanelSection>
      <Show when={disc.canChange()}>
        <PanelSection title="Disc">
          <DropdownField label="Current disc" bottomSeparator="none" value={String(disc.current())} options={disc.discs().map((_, index) => ({ value: String(index), label: `Disc ${index + 1}` }))}
            onChange={value => disc.change(Number(value))} />
        </PanelSection>
      </Show>
    </SidePanel>
    <ConfirmModal open={confirm()} onClose={() => setConfirm(false)} title="Exit game?" description="Unsaved progress will be lost." confirm="Exit game" danger onConfirm={() => shell.exitGame()} />
  </>;
}
