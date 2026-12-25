import { For, Show, createEffect, createMemo, createResource, createSignal, onCleanup } from "solid-js";
import { LibraryAchievements } from "@polymer-fe/frontend/achievements";
import { platformName, useShell } from "../app/shell";
import { ActionButton, Dialog, Icon, OptionStrip, Row, type IconName } from "../ui/controls";
import { gameImage, tint } from "../ui/bubble";
import { useSounds } from "../ui/sounds";
import { Fold } from "../ui/fold";
import { span } from "../home/motion";
import { ControllerOrderDialog } from "./ControllerOrderDialog";

const EMULATOR_ICONS = import.meta.glob<string>("../../../../*/icon.png", { eager: true, query: "?url", import: "default" });

type Panel = "info" | "emulator" | "achievements" | "order" | null;

function useAchievements(path: string) {
  const library = new LibraryAchievements(window.Polymer);
  const [version, setVersion] = createSignal(0);
  onCleanup(library.onChange(() => setVersion(value => value + 1)));
  return createResource(version, () => library.load(path))[0];
}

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
  const achievements = useAchievements(props.path);
  const [panel, setPanel] = createSignal<Panel>(null);
  const [unprepared, setUnprepared] = createSignal(false);
  const current = () => home.view() === props.index + 1;
  const offset = () => home.opened() === props.path ? 0 : props.index + 1 - home.camera.value();
  const grown = () => home.opened() === props.path ? span(home.opening.value(), 0.62, 1) : 1;
  const peel = () => home.area() === props.path || home.peeled() === props.path ? home.peel.value() : 0;
  const fold = createMemo(() => new Fold(home.unit(), peel()));
  const prepared = () => shell.state.prepared[props.path];
  const played = () => shell.lastPlayed(props.path);
  createEffect(() => {
    const entry = game();
    if (current() && entry && !prepared()) void shell.prepare(entry).catch(error => { setUnprepared(true); shell.fail(error); });
  });
  const emulator = () => prepared()?.draft.selectedEmulator || game()!.emulator;
  const start = () => { const entry = game(); if (!entry) return; sounds.play("launch"); void shell.start(prepared() ? { ...entry, emulator: prepared()!.draft.selectedEmulator } : entry); };
  const image = () => gameImage(game()) ?? showcase()?.cover;
  const candidates = () => (prepared()?.draft.candidates ?? []).map(candidate => ({ value: candidate.id, label: candidate.id }));

  let grabbed: { id: number; x: number; y: number; moved: boolean } | null = null;
  const grab = (event: PointerEvent) => {
    if (!current() || home.peeled()) return;
    grabbed = { id: event.pointerId, x: event.clientX, y: event.clientY, moved: false };
    (event.currentTarget as Element).setPointerCapture?.(event.pointerId);
  };
  const pull = (event: PointerEvent) => {
    if (!grabbed || event.pointerId !== grabbed.id) return;
    const travel = (grabbed.x - event.clientX) + (event.clientY - grabbed.y);
    grabbed.moved ||= Math.abs(travel) > 8;
    if (grabbed.moved) home.peel.jump(fold().progress(travel));
  };
  const drop = () => {
    const moved = grabbed?.moved;
    grabbed = null;
    if (!moved || home.peel.value() > 0.25) props.onClose();
    else home.peel.to(0);
  };

  return <Show when={game() && Math.abs(offset()) < 1}>
    <section class="ob-area" data-area={props.path} data-current={current() ? "" : undefined} aria-label={game()!.name}
      style={{ transform: `translateX(${(offset() * window.innerWidth).toFixed(2)}px) scale(${(0.28 + 0.72 * grown()).toFixed(4)})`, opacity: Math.min(1, grown() * 2.4).toFixed(3) }}>
      <div class="ob-area-sheet" style={{ "clip-path": fold().sheet }}>
        <AreaBack name={game()!.name} background={showcase()?.background} image={image()} />
        <div class="ob-area-light" style={{ "background-image": fold().shadow }} />
      </div>
      <Show when={peel() < 1}><div class="ob-area-sheet ob-area-flap" style={{ "clip-path": fold().flap, transform: fold().mirror }}>
        <AreaBack name={game()!.name} background={showcase()?.background} image={image()} />
        <div class="ob-area-light" style={{ "background-image": fold().light }} />
      </div></Show>
      <div class="ob-area-content" style={{ opacity: (span(grown(), 0.35, 1) * (1 - span(peel(), 0.38, 0.85))).toFixed(3) }}>
        <Show when={showcase()?.logo} fallback={<h1 class="ob-area-title">{game()!.name}</h1>}>{src => <img class="ob-area-logo" src={src()} alt={game()!.name} />}</Show>
        <div class="ob-links">
          <HeaderButton icon="info" label="Information" color="#1786d8" onClick={() => setPanel("info")} />
          <HeaderButton icon="gamepad" label="Controller order" color="#d8413a" onClick={() => setPanel("order")} />
          <HeaderButton icon="settings" label="Emulator" color="#5b8a24" onClick={() => setPanel("emulator")} />
        </div>
        <button type="button" class="ob-gate" data-autofocus="" onClick={start}>
          <span class="ob-gate-art" style={{ "background-color": image() ? "#16202e" : tint(game()!.name) }}><Show when={image()}>{src => <img src={src()} alt="" />}</Show></span>
          <span class="ob-gate-label">{game()!.suspended ? "Continue" : "Start"}</span>
        </button>
        <div class="ob-area-frames">
          <AreaFrame caption="Last played" value={played() ? new Date(played()).toLocaleDateString() : "Never"} image={showcase()?.cover} onClick={() => setPanel("info")} />
          <Show when={achievements()}>{set => <AreaFrame caption="Achievements" value={`${set().completion.unlocked} of ${set().completion.total} earned`} image={set().achievements.find(item => item.unlocked)?.badgeUrl} onClick={() => setPanel("achievements")} />}</Show>
          <AreaFrame caption={platformName(game()!.platform)} value={emulator() || (prepared() || unprepared() ? "Choose an emulator" : "")} image={EMULATOR_ICONS[`../../../../${emulator()}/icon.png`]} onClick={() => setPanel("emulator")} />
        </div>
      </div>
      <button type="button" class="ob-corner" tabIndex={-1} data-still="" aria-label="Close" on:pointerdown={grab} on:pointermove={pull} on:pointerup={drop} on:pointercancel={() => { grabbed = null; home.peel.to(0); }} />
      <Dialog open={panel() === "info"} title={game()!.name} onClose={() => setPanel(null)} buttons={<ActionButton action="back" label="Close" focusable data-autofocus onClick={() => setPanel(null)} />}>
        <Row icon="gamepad" caption="Platform" label={platformName(game()!.platform)} />
        <Row icon="refresh" caption="Last played" label={played() ? new Date(played()).toLocaleString() : "Never"} />
        <Show when={game()!.suspended}>{suspended => <Row icon="pause" caption="Suspended in" label={`${suspended().emulator} ${suspended().version}`} />}</Show>
        <Row icon="folder" caption="File" label={props.path} />
      </Dialog>
      <Dialog open={panel() === "emulator"} title="Emulator" onClose={() => setPanel(null)} buttons={<ActionButton action="back" label="Close" focusable onClick={() => setPanel(null)} />}>
        <Show when={candidates().length} fallback={<p>No installed emulator can run this game.</p>}>
          <OptionStrip label="Start this game with" value={prepared()!.draft.selectedEmulator} options={candidates()} onChange={value => shell.selectEmulator(props.path, value)} />
        </Show>
      </Dialog>
      <Dialog open={panel() === "achievements"} title="Achievements" class="ob-states" onClose={() => setPanel(null)} buttons={<ActionButton action="back" label="Close" focusable onClick={() => setPanel(null)} />}>
        <For each={achievements()?.achievements}>{item => <div class="ob-row ob-achievement" data-locked={item.unlocked ? undefined : ""} tabIndex={0}>
          <img src={item.unlocked ? item.badgeUrl : item.badgeLockedUrl} alt="" />
          <div class="ob-row-text"><span>{item.title}</span><small>{item.description}</small></div>
          <span>{item.points}</span>
        </div>}</For>
      </Dialog>
      <Show when={panel() === "order"}><ControllerOrderDialog mappings={[]} onDone={() => setPanel(null)} /></Show>
    </section>
  </Show>;
}
