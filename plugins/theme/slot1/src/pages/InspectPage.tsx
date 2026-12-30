import { For, Show, createMemo, createSignal } from "solid-js";
import { emulatorName } from "@polymer-fe/frontend/emulators";
import { useAchievements } from "@polymer-fe/solid/achievements";
import { createResource } from "@polymer-fe/solid/state";
import { SaveProfiles, type Profile } from "../app/saveProfiles";
import { platformName, useShell } from "../app/shell";
import { BatteryProfile } from "@polymer-fe/frontend/saves";
import { SaveProfileStrip } from "../ui/SaveProfileStrip";
import { ActionButton, Dialog, OptionStrip, Page, Row } from "../ui/controls";
import { CartStage } from "../ui/cart";
import { Customize } from "./Customize";
import { EmulatorSettings } from "./EmulatorSettings";

function GameProfile(props: { platform: string; suspended: boolean }) {
  const shell = useShell();
  const [selection, { mutate }] = createResource(() => shell.state.launchableId, id => shell.profiles.forGame(id, props.platform));
  const current = () => selection()?.options.find(item => item.volumes[0]?.id === selection()?.id);
  const select = async (launchableId: string, options: Profile[], id: string | null) => {
    const volume = (id ? options.find(item => item.volumes[0]?.id === id) : options[0])?.volumes[0];
    if (volume?.kind === "battery") await BatteryProfile.select(volume);
    else await shell.profiles.select(launchableId, id);
    if (selection()?.launchableId === launchableId) mutate({ launchableId, options, id });
  };
  return <Show when={selection.state === "ready" && selection()}
    fallback={<Show when={selection.error}><Row icon="save" label="Couldn’t load save profiles" /></Show>}>
    {data => <>
      <Show when={data().id && !current()}><Row icon="save" label="Save profile unavailable. Select another." /></Show>
      <SaveProfileStrip label="Save profile" platform={props.platform} options={data().options} value={current() ?? data().options[0]}
        onCreate={props.suspended ? undefined : ({ volumes, id }) => select(data().launchableId, SaveProfiles.choices(volumes, props.platform), id)}
        onChange={item => {
          const { launchableId, options } = data();
          const id = item === options[0] ? null : item.volumes[0].id;
          if (props.suspended && id !== data().id) return shell.fail(new Error("Resume and close the game before changing save profiles."));
          void select(launchableId, options, id).catch(shell.fail);
        }} />
    </>}
  </Show>;
}

function Achievements(props: { path: string }) {
  const game = useAchievements(() => props.path);
  return <Show when={game()}>{set => <>
    <h2 class="sk-heading">Achievements · {set().completion.unlocked} of {set().completion.total} earned</h2>
    <For each={set().achievements}>{achievement => <div class={["sk-row sk-achievement", { "sk-achievement-locked": !achievement.unlocked }]} tabindex={0}>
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
  let panel!: HTMLElement;
  const draft = () => shell.state.draft;
  const game = createMemo(() => shell.state.games.find(entry => entry.path === draft()?.path));
  const [custom, setCustom] = createSignal(false);
  const [settings, setSettings] = createSignal(false);
  const emulator = () => draft()?.candidates.find(item => item.id === draft()?.selectedEmulator);
  const showSettings = (open: boolean) => {
    setSettings(open);
    requestAnimationFrame(() => {
      const scroll = panel.querySelector<HTMLElement>(".sk-panel-scroll")!;
      scroll.scrollTop = open ? 0 : scroll.scrollHeight;
      const selector = open ? ".sk-strip, .sk-slider, button.sk-row, .sk-panel-buttons button" : "button.sk-row";
      panel.querySelector<HTMLElement>(selector)?.focus();
    });
  };
  const [restore, setRestore] = createSignal(false);
  const [scraping, setScraping] = createSignal(false);
  const swap = () => {
    setCustom(value => !value);
    requestAnimationFrame(() => {
      panel.querySelector(".sk-panel-scroll")!.scrollTop = 0;
      panel.querySelector<HTMLElement>("[data-autofocus]")?.focus();
    });
  };
  const scrape = async (reset = false) => {
    const path = draft()?.path;
    if (scraping() || !path) return;
    setRestore(false);
    setScraping(true);
    try {
      const record = await shell.inspectedGame();
      if (reset) CartStage.setLook(path, { name: CartStage.look(path)?.name });
      const job = await window.Polymer.scraping.start(record.id);
      await window.Polymer.jobs.wait(job.id);
    } catch (error) {
      shell.fail(error);
    } finally {
      setScraping(false);
    }
  };
  const [removal, setRemoval] = createSignal<"closed" | "confirm" | "busy">("closed");
  const cancel = () => { if (removal() !== "busy") setRemoval("closed"); };
  const remove = async () => {
    if (removal() !== "confirm") return;
    setRemoval("busy");
    try {
      await shell.removeGame();
    } catch (error) {
      setRemoval("closed");
      shell.fail(error);
    }
  };
  let drag: { id: number; x: number; y: number; scroll: HTMLElement; left: number; top: number; horizontal?: boolean } | undefined;
  const scroll = (event: PointerEvent) => {
    if (!drag || drag.id !== event.pointerId) return;
    const dx = drag.x - event.clientX, dy = drag.y - event.clientY;
    if (drag.horizontal === undefined) {
      if (Math.max(Math.abs(dx), Math.abs(dy)) < 5) return;
      drag.horizontal = drag.scroll !== event.currentTarget && Math.abs(dx) > Math.abs(dy);
      (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    }
    if (drag.horizontal) drag.scroll.scrollLeft = drag.left + dx;
    else (event.currentTarget as HTMLElement).scrollTop = drag.top + dy;
  };
  const time = CartStage.clock();
  const label = CartStage.label(shell.library, () => game() ?? (draft() ? { path: draft()!.path } : undefined));
  const model = () => CartStage.model(draft()?.platform ?? "", label());
  const turn = CartStage.turning(time);
  const pose = createMemo(() => shell.download() ? CartStage.downloading(draft()!.platform, time()) : CartStage.pose(0, time(), turn()));
  const look = () => CartStage.look(draft()?.path) ?? {};
  const lastPlayed = () => { const at = draft() && shell.lastPlayed(draft()!.path); return at ? new Date(at).toLocaleString() : "Never"; };
  const emulators = () => (draft()?.candidates ?? []).map(candidate => ({ value: candidate.id, label: emulatorName(candidate.id) }));
  const moveRow = (step: number) => {
    const rows = Array.from(panel.querySelectorAll<HTMLElement>(".sk-name-row, .sk-style-row, .sk-slider, .sk-strip, button.sk-row, .sk-achievement, .sk-art-actions, .sk-panel-buttons"));
    const index = rows.findIndex(row => row.contains(document.activeElement));
    if (index < 0) return false;
    const row = rows[index + step];
    if (!row) return true;
    const target = row.querySelector<HTMLElement>('[aria-checked="true"], [aria-label="Favourite"], .sk-remove-game, .sk-play, .sk-settings-back') ?? row;
    target.focus();
    if (row.closest(".sk-panel-scroll")) (row.closest(".sk-styles, .sk-slider-field, .sk-identity") ?? row).scrollIntoView({ block: "nearest" });
    return true;
  };
  return <Page onAction={action => {
    if (settings() && action.type === "back") { showSettings(false); return true; }
    if (settings() && (action.type === "details" || action.type === "confirm")) return true;
    if (action.type === "details") { swap(); return true; }
    if (action.type === "back") { shell.closeInspect(); return true; }
    if (action.type === "confirm") { void shell.launch(); return true; }
    if (action.type === "move" && action.direction === "up") return moveRow(-1);
    if (action.type === "move" && action.direction === "down") return moveRow(1);
    return false;
  }}>
    <Show when={draft()}>{draft => <div class="sk-sheet">
      <div class="sk-inspect-cart">
        <model-viewer src={model().src} {...CartStage.bindings(model(), label(), look())} field-of-view="20deg"
          style={{ width: `${100 * CartStage.density}%`, height: `${100 * CartStage.density}%`, "transform-origin": "top left", transform: `scale(${1 / CartStage.density})` }}
          camera-orbit={pose().orbit} orientation={pose().orientation} />
      </div>
      <section ref={panel} class="sk-panel sk-inspect-panel">
        <h2 class="sk-panel-title">{settings() ? "Emulator Settings" : custom() ? "Customize" : "Inspect"}</h2>
        <div class="sk-panel-scroll" onPointerDown={event => {
          const scroll = (event.target as HTMLElement).closest<HTMLElement>(".sk-style-row") ?? event.currentTarget;
          drag = { id: event.pointerId, x: event.clientX, y: event.clientY, scroll, left: scroll.scrollLeft, top: event.currentTarget.scrollTop };
        }} onPointerMove={scroll} onPointerUp={() => { drag = undefined; }} onPointerCancel={() => { drag = undefined; }}>
          <Show when={settings() && emulator()}>{current => <EmulatorSettings emulator={current()} />}</Show>
          <Show when={!settings()}>
            <Show when={custom()} fallback={<>
              <h1 class="sk-inspect-name">{look().name || game()?.name || draft().name}</h1>
              <Row icon="gamepad" caption="Platform" label={platformName(draft().platform)} />
              <GameProfile platform={draft().platform} suspended={!!game()?.suspended} />
              <Row icon="refresh" caption="Last played" label={lastPlayed()} />
              <Row icon="folder" caption="File" label={decodeURI(draft().path)} />
              <Achievements path={draft().path} />
            </>}>
              <Customize path={draft().path} name={game()?.name ?? draft().name} disc={model().disc} />
            </Show>
            <OptionStrip label="Emulator" value={draft().selectedEmulator} options={emulators()} onChange={value => shell.selectEmulator(value)} />
            <Show when={emulator()}><Row icon="settings" label="Emulator Settings" onActivate={() => showSettings(true)} /></Show>
          </Show>
        </div>
        <Show when={!settings()} fallback={<div class="sk-panel-buttons">
          <ActionButton class="sk-settings-back" action="back" label="Back" focusable onClick={() => showSettings(false)} />
        </div>}>
          <div class="sk-art-actions">
            <ActionButton tone="cyan" icon="refresh" label={scraping() ? "Scraping…" : "Rescrape"} tooltip focusable onClick={() => void scrape()} />
            <ActionButton class="sk-restore" icon="restore" label="Restore Original Art" tooltip focusable onClick={() => { if (!scraping()) setRestore(true); }} />
            <ActionButton class="sk-remove-game" tone="red" icon="delete" label="Remove Game" tooltip focusable onClick={() => setRemoval("confirm")} />
          </div>
          <div class="sk-panel-buttons">
            <ActionButton action="back" tone="red" label="Close" focusable onClick={() => shell.closeInspect()} />
            <ActionButton action="details" label={custom() ? "Inspect" : "Customize"} focusable onClick={swap} />
            <ActionButton class="sk-play" action="confirm" icon="play" tone="green" label="Play" focusable data-autofocus={!custom()} onClick={() => void shell.launch()} />
          </div>
        </Show>
      </section>
      <Dialog open={restore()} title="Restore Original Art?" onClose={() => setRestore(false)} buttons={<>
        <ActionButton label="Cancel" focusable data-autofocus onClick={() => setRestore(false)} />
        <ActionButton tone="cyan" label="Restore" focusable onClick={() => void scrape(true)} />
      </>}>
        <p>Reset the material, color, foil and cover adjustments for {look().name || game()?.name || draft().name} and rescrape the artwork?</p>
      </Dialog>
      <Dialog open={removal() !== "closed"} title="Remove Game?" onClose={cancel} buttons={<>
        <ActionButton label="Cancel" focusable data-autofocus onClick={cancel} />
        <ActionButton tone="red" icon="delete" label={removal() === "busy" ? "Removing…" : "Remove"} focusable onClick={() => void remove()} />
      </>}>
        <p>Remove {game()?.name ?? draft().name}{model().disc ? " and all its discs" : ""} from the library? Game files and saves will stay on the device.</p>
      </Dialog>
    </div>}</Show>
  </Page>;
}
