import { For, Show, createEffect, createMemo, createResource, createSignal, on, onCleanup } from "solid-js";
import { LibraryAchievements } from "@polymer-fe/frontend/achievements";
import { platformName, useShell } from "../app/shell";
import { ActionButton, OptionStrip, Page, Row } from "../ui/controls";
import { CartStage } from "../ui/cart";

function Achievements(props: { path: string }) {
  const library = new LibraryAchievements(window.Polymer);
  const [version, setVersion] = createSignal(0);
  onCleanup(library.onChange(() => setVersion(value => value + 1)));
  const [game] = createResource(() => ({ path: props.path, version: version() }), ({ path }) => library.load(path));
  return <Show when={game()}>{set => <>
    <h2 class="sk-heading">Achievements · {set().completion.unlocked} of {set().completion.total} earned</h2>
    <For each={set().achievements}>{achievement => <div class="sk-row sk-achievement" classList={{ "sk-achievement-locked": !achievement.unlocked }} tabIndex={0}>
      <img src={achievement.unlocked ? achievement.badgeUrl : achievement.badgeLockedUrl} alt="" />
      <div class="sk-row-text">
        <Show when={achievement.unlocked}>{unlocked => <small>Earned {new Date(unlocked().at).toLocaleDateString()}{unlocked().hardcore ? " · Hardcore" : ""}</small>}</Show>
        <span>{achievement.title}</span>
        <p>{achievement.description}</p>
      </div>
      <span class="sk-achievement-points">{achievement.points}</span>
    </div>}</For>
  </>}</Show>;
}

export function InspectPage() {
  const shell = useShell();
  const draft = () => shell.state.draft;
  const game = createMemo(() => shell.state.games.find(entry => entry.path === draft()?.path));
  const model = () => CartStage.model(draft()?.platform ?? "");
  const time = CartStage.clock();
  const label = CartStage.label(shell.library, () => game() ?? (draft() ? { path: draft()!.path } : undefined));
  const [turn, setTurn] = createSignal<[number, number]>([0, 0]);
  createEffect(on(time, (now, before = now) => {
    const stick = window.Polymer.controllers.players.map(player => window.Polymer.input.get(player.index)?.rightStick).find(value => value && Math.hypot(...value) > 8000);
    if (!stick) return now;
    const step = (value: number) => value / 32767 * 180 * (now - before);
    setTurn(([tilt, swivel]) => [Math.max(-80, Math.min(80, tilt + step(stick[1]))), (swivel + step(stick[0])) % 360]);
    return now;
  }));
  const pose = createMemo(() => CartStage.pose(0, time(), turn()));
  const look = () => CartStage.look(draft()?.path) ?? {};
  const title = (id: string) => id.split("_").map(word => word[0].toUpperCase() + word.slice(1)).join(" ");
  const finishes = () => [{ value: "", label: "Original" }, ...(model().disc ? CartStage.discFinishes : CartStage.finishes.map(finish => finish.id)).map(id => ({ value: id, label: title(id) }))];
  const colors = [{ value: "", label: "Default" }, ...Object.keys(CartStage.colors).map(color => ({ value: color, label: color[0].toUpperCase() + color.slice(1) }))];
  const restyle = (change: { finish?: string; color?: string }) => { const path = draft()?.path; if (path) CartStage.setLook(path, { ...look(), ...change }); };
  const lastPlayed = () => { const at = draft() && shell.lastPlayed(draft()!.path); return at ? new Date(at).toLocaleString() : "Never"; };
  const emulators = () => (draft()?.candidates ?? []).map(candidate => ({ value: candidate.id, label: candidate.id }));
  return <Page onAction={action => {
    if (action.stick === "right") return true;
    if (action.type === "back") { shell.closeInspect(); return true; }
    if (action.type === "confirm") { void shell.launch(); return true; }
    return false;
  }}>
    <Show when={draft()}>{draft => <div class="sk-sheet">
      <div class="sk-inspect-cart">
        <model-viewer attr:src={model().src} {...CartStage.bindings(model(), label(), look())} attr:field-of-view="20deg"
          attr:camera-orbit={pose().orbit} attr:orientation={pose().orientation} />
      </div>
      <section class="sk-panel sk-inspect-panel">
        <h2 class="sk-panel-title">Inspect</h2>
        <div class="sk-panel-scroll">
          <h1 class="sk-inspect-name">{game()?.name ?? draft().name}</h1>
          <Row icon="gamepad" caption="Platform" label={platformName(draft().platform)} />
          <OptionStrip label="Emulator" value={draft().selectedEmulator} options={emulators()} onChange={value => shell.selectEmulator(value)} />
          <OptionStrip label="Finish" value={finishes().some(option => option.value === look().finish) ? look().finish! : ""} options={finishes()} onChange={finish => restyle({ finish: finish || undefined })} />
          <Show when={!model().disc && look().finish}><OptionStrip label="Color" value={look().color ?? ""} options={colors} onChange={color => restyle({ color: color || undefined })} /></Show>
          <Row icon="refresh" caption="Last played" label={lastPlayed()} />
          <Row icon="folder" caption="File" label={decodeURI(draft().path)} />
          <Achievements path={draft().path} />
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
