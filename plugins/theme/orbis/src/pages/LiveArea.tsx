import { For, Show, createTrackedEffect, createMemo, createSignal } from "solid-js";
import { createResource } from "@polymer-fe/solid/state";
import { emulatorName } from "@polymer-fe/frontend/emulators";
import { useAchievements } from "@polymer-fe/solid/achievements";
import { usePluginIcon } from "@polymer-fe/solid/jobs";
import { platformName, useShell } from "../app/shell";
import { ActionButton, Dialog, Icon, Row, type IconName } from "../ui/controls";
import { gameImage, tint } from "../ui/bubble";
import { useSounds } from "../ui/sounds";
import { Fold } from "../ui/fold";
import { span } from "../home/motion";
import { GameSettings } from "./GameSettings";
import { SaveProfileDialog } from "./SaveProfileDialog";
import { ControllerOrderDialog } from "./ControllerOrderDialog";

type Panel = "info" | "settings" | "achievements" | "order" | "profile" | null;

function HeaderButton(props: { icon: IconName; label: string; color: string; onClick(): void }) {
  return <button type="button" class="ob-link" aria-label={props.label} style={{ color: props.color }} onClick={props.onClick}><Icon name={props.icon} /></button>;
}

function AreaFrame(props: { caption: string; value: string; image?: string; onClick(): void }) {
  return <button type="button" class="ob-area-frame" onClick={props.onClick}>
    <Show when={props.image}>{src => <img src={src()} alt="" />}</Show>
    <span class="ob-row-text"><small>{props.caption}</small><span>{props.value}</span></span>
  </button>;
}

/** The background of a LiveArea, printed on both sides of its sheet. */
function AreaBack(props: { name: string; background?: string; image?: string }) {
  return <div class="ob-area-back" style={{ "background-color": tint(props.name) }}>
    <Show when={props.background} fallback={<Show when={props.image}>{src => <img class="ob-area-blur" src={src()} alt="" />}</Show>}>{src => <img src={src()} alt="" />}</Show>
  </div>;
}

export function LiveArea(props: { path: string; index: number; onClose(): void }) {
  const shell = useShell(), home = shell.home, sounds = useSounds();
  const game = createMemo(() => shell.game(props.path));
  const [showcase] = createResource(() => props.path, path => shell.library.showcase(path).catch(() => undefined));
  const achievements = useAchievements(() => props.path);
  const [panel, setPanel] = createSignal<Panel>(null);
  const [unprepared, setUnprepared] = createSignal(false);
  const current = () => home.view() === props.index + 1;
  const offset = () => home.opened() === props.path ? 0 : props.index + 1 - home.camera.value();
  const grown = () => home.opened() === props.path ? span(home.opening.value(), 0.62, 1) : 1;
  const turning = () => home.area() === props.path || home.peeled() === props.path;
  const fold = createMemo(() => new Fold(home.unit(), turning() ? home.peel.corner() : Fold.rest));
  const prepared = () => shell.state.prepared[props.path];
  const played = () => shell.lastPlayed(props.path);
  createTrackedEffect(() => {
    const entry = game();
    if (current() && entry && !prepared()) void shell.prepare(entry).catch(error => { setUnprepared(true); shell.fail(error); });
  });
  const emulator = () => prepared()?.draft.selectedEmulator || game()?.emulator || "";
  const emulatorIcon = usePluginIcon(() => emulator() || undefined);
  const start = () => { const entry = game(); if (!entry) return; sounds.play("launch"); void shell.start(prepared() ? { ...entry, emulator: prepared()!.draft.selectedEmulator } : entry); };
  const image = () => gameImage(game()) ?? showcase()?.cover;

  const grab = (event: PointerEvent) => {
    if (!current() || home.peeled()) return;
    home.peel.grab(event);
    (event.currentTarget as Element).setPointerCapture?.(event.pointerId);
  };
  const drop = (event: PointerEvent) => { if (home.peel.drop(event)) props.onClose(); };

  return <Show when={game() && Math.abs(offset()) < 1}>
    <section class="ob-area" data-area={props.path} data-current={current() ? "" : undefined} aria-label={game()!.name}
      style={{ transform: `translateX(${(offset() * window.innerWidth).toFixed(2)}px) scale(${(0.28 + 0.72 * grown()).toFixed(4)})`, opacity: Math.min(1, grown() * 2.4).toFixed(3) }}>
      <div class="ob-area-sheet" style={{ "clip-path": fold().sheet }}>
        <AreaBack name={game()!.name} background={showcase()?.background} image={image()} />
        <div class="ob-area-light" style={{ "background-image": fold().shadow }} />
      </div>
      <Show when={!turning() || !home.peel.gone()}><div class="ob-area-sheet ob-area-flap" style={{ "clip-path": fold().flap, transform: fold().mirror }}>
        <AreaBack name={game()!.name} background={showcase()?.background} image={image()} />
        <div class="ob-area-light" style={{ "background-image": fold().light }} />
      </div></Show>
      <div class="ob-area-content" style={{ opacity: (span(grown(), 0.35, 1) * fold().shown).toFixed(3) }}>
        <Show when={showcase()?.logo} fallback={<h1 class="ob-area-title">{game()!.name}</h1>}>{src => <img class="ob-area-logo" src={src()} alt={game()!.name} />}</Show>
        <div class="ob-links">
          <HeaderButton icon="info" label="Information" color="#1786d8" onClick={() => setPanel("info")} />
          <HeaderButton icon="gamepad" label="Controller order" color="#d8413a" onClick={() => setPanel("order")} />
          <HeaderButton icon="save" label="Save profile" color="#8154b5" onClick={() => setPanel("profile")} />
          <HeaderButton icon="settings" label="Settings" color="#5b8a24" onClick={() => setPanel("settings")} />
        </div>
        <button type="button" class="ob-gate" data-autofocus="" onClick={start}>
          <span class="ob-gate-art" style={{ "background-color": image() ? "#16202e" : tint(game()!.name) }}><Show when={image()}>{src => <img src={src()} alt="" />}</Show></span>
          <span class="ob-gate-label">{game()!.suspended ? "Continue" : "Start"}</span>
        </button>
        <div class="ob-area-frames">
          <AreaFrame caption="Last played" value={played() ? new Date(played()).toLocaleDateString() : "Never"} image={showcase()?.cover} onClick={() => setPanel("info")} />
          <Show when={achievements()}>{set => <AreaFrame caption="Achievements" value={`${set().completion.unlocked} of ${set().completion.total} earned`} image={set().achievements.find(item => item.unlocked)?.badgeUrl} onClick={() => setPanel("achievements")} />}</Show>
          <AreaFrame caption={platformName(game()!.platform)} value={emulatorName(emulator()) || (prepared() || unprepared() ? "Choose an emulator" : "")} image={emulatorIcon() ?? undefined} onClick={() => setPanel("settings")} />
        </div>
      </div>
      <button type="button" class="ob-corner" tabindex={-1} data-still="" aria-label="Close" onPointerDown={grab} onPointerMove={event => home.peel.pull(event)} onPointerUp={drop} onPointerCancel={() => home.peel.release()} />
      <Dialog open={panel() === "info"} title={game()!.name} onClose={() => setPanel(null)} buttons={<ActionButton action="back" label="Close" focusable data-autofocus onClick={() => setPanel(null)} />}>
        <Row icon="gamepad" caption="Platform" label={platformName(game()!.platform)} />
        <Row icon="refresh" caption="Last played" label={played() ? new Date(played()).toLocaleString() : "Never"} />
        <Show when={game()!.suspended}>{suspended => <Row icon="pause" caption="Suspended in" label={`${emulatorName(suspended().emulator)} ${suspended().version}`} />}</Show>
        <Row icon="folder" caption="File" label={props.path} />
      </Dialog>
      <Show when={panel() === "settings"}><GameSettings path={props.path} unprepared={unprepared()} onClose={() => setPanel(null)} /></Show>
      <Show when={panel() === "profile"}><SaveProfileDialog prepared={prepared()} unavailable={unprepared()} suspended={!!game()!.suspended} onClose={() => setPanel(null)} /></Show>
      <Dialog open={panel() === "achievements"} title="Achievements" class="ob-states" onClose={() => setPanel(null)} buttons={<ActionButton action="back" label="Close" focusable onClick={() => setPanel(null)} />}>
        <For each={achievements()?.achievements}>{item => <div class="ob-row ob-achievement" data-locked={item.unlocked ? undefined : ""} tabindex={0}>
          <img src={item.unlocked ? item.badgeUrl : item.badgeLockedUrl} alt="" />
          <div class="ob-row-text"><span>{item.title}</span><small>{item.description}</small></div>
          <span>{item.points}</span>
        </div>}</For>
      </Dialog>
      <Show when={panel() === "order"}><ControllerOrderDialog mappings={[]} onDone={() => setPanel(null)} /></Show>
    </section>
  </Show>;
}
