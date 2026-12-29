import { For, Show, createMemo, createSignal } from "solid-js";
import { emulatorName } from "@polymer-fe/frontend/emulators";
import { useAchievements } from "@polymer-fe/solid/achievements";
import { platformName, useShell } from "../app/shell";
import { ActionButton, Dialog, OptionStrip, Page, Row, Swatches } from "../ui/controls";
import { CartStage } from "../ui/cart";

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
  const time = CartStage.clock();
  const label = CartStage.label(shell.library, () => game() ?? (draft() ? { path: draft()!.path } : undefined));
  const model = () => CartStage.model(draft()?.platform ?? "", label());
  const turn = CartStage.turning(time);
  const pose = createMemo(() => shell.download() ? CartStage.downloading(draft()!.platform, time()) : CartStage.pose(0, time(), turn()));
  const look = () => CartStage.look(draft()?.path) ?? {};
  const title = (id: string) => id.split("_").map(word => word[0].toUpperCase() + word.slice(1)).join(" ");
  const finishes = () => [{ value: "", label: "Original" }, ...(model().disc ? CartStage.discFinishes : CartStage.finishes.map(finish => finish.id)).map(id => ({ value: id, label: title(id) }))];
  const restyle = (change: { finish?: string; color?: string }) => { const path = draft()?.path; if (path) CartStage.setLook(path, { ...look(), ...change }); };
  const lastPlayed = () => { const at = draft() && shell.lastPlayed(draft()!.path); return at ? new Date(at).toLocaleString() : "Never"; };
  const emulators = () => (draft()?.candidates ?? []).map(candidate => ({ value: candidate.id, label: emulatorName(candidate.id) }));
  return <Page onAction={action => {
    if (action.type === "back") { shell.closeInspect(); return true; }
    if (action.type === "confirm") { void shell.launch(); return true; }
    if (action.type === "move" && action.direction === "up" && document.activeElement?.closest(".sk-panel-buttons")) {
      panel.querySelector<HTMLButtonElement>(".sk-remove-game")?.focus();
      return true;
    }
    if (action.type === "move" && action.direction === "down" && document.activeElement?.matches(".sk-remove-game")) {
      panel.querySelector<HTMLButtonElement>("[data-autofocus]")?.focus();
      return true;
    }
    return false;
  }}>
    <Show when={draft()}>{draft => <div class="sk-sheet">
      <div class="sk-inspect-cart">
        <model-viewer src={model().src} {...CartStage.bindings(model(), label(), look())} field-of-view="20deg"
          style={{ width: `${100 * CartStage.density}%`, height: `${100 * CartStage.density}%`, "transform-origin": "top left", transform: `scale(${1 / CartStage.density})` }}
          camera-orbit={pose().orbit} orientation={pose().orientation} />
      </div>
      <section ref={panel} class="sk-panel sk-inspect-panel">
        <h2 class="sk-panel-title">Inspect</h2>
        <div class="sk-panel-scroll">
          <h1 class="sk-inspect-name">{game()?.name ?? draft().name}</h1>
          <Row icon="gamepad" caption="Platform" label={platformName(draft().platform)} />
          <OptionStrip label="Emulator" value={draft().selectedEmulator} options={emulators()} onChange={value => shell.selectEmulator(value)} />
          <h2 class="sk-heading">Material</h2>
          <OptionStrip label="Type" value={finishes().some(option => option.value === look().finish) ? look().finish! : ""} options={finishes()} onChange={finish => restyle({ finish: finish || undefined })} />
          <Show when={!model().disc}>
            <h2 class="sk-heading">Color</h2>
            <Swatches label="Color" value={look().finish ? look().color : undefined} colors={CartStage.colors} onChange={color => restyle({ finish: look().finish ?? "opaque", color })} />
          </Show>
          <Row icon="refresh" caption="Last played" label={lastPlayed()} />
          <Row icon="folder" caption="File" label={decodeURI(draft().path)} />
          <Achievements path={draft().path} />
        </div>
        <ActionButton class="sk-remove-game" icon="delete" label="Remove Game" focusable onClick={() => setRemoval("confirm")} />
        <div class="sk-panel-buttons">
          <ActionButton action="back" tone="red" label="Close" focusable onClick={() => shell.closeInspect()} />
          <div class="sk-spacer" />
          <ActionButton action="confirm" icon="play" tone="green" label="Play" focusable data-autofocus onClick={() => void shell.launch()} />
        </div>
      </section>
      <Dialog open={removal() !== "closed"} title="Remove Game?" onClose={cancel} buttons={<>
        <ActionButton label="Cancel" focusable data-autofocus onClick={cancel} />
        <ActionButton tone="red" icon="delete" label={removal() === "busy" ? "Removing…" : "Remove"} focusable onClick={() => void remove()} />
      </>}>
        <p>Remove {game()?.name ?? draft().name}{model().disc ? " and all its discs" : ""} from the library? Game files and saves will stay on the device.</p>
      </Dialog>
    </div>}</Show>
  </Page>;
}
