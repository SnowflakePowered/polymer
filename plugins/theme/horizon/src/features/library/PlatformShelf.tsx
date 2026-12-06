import { For, Show, createResource, onMount } from "solid-js";
import { useShell } from "../../app/shell-context";
import { Icon, useInputScope } from "../../ui";
import "./PlatformShelf.css";

const files = import.meta.glob("../../assets/controllers/*.svg", { eager: true, query: "?url", import: "default" }) as Record<string, string>;
const CONTROLLERS: Readonly<Record<string, string>> = {
  A2600_JOYSTICK_CONTROLLER: "cx40", "3DS_LAYOUT": "3ds", DC_CONTROLLER: "dreamcast", DSI_LAYOUT: "ds-lite", NDS_LAYOUT: "ds-lite",
  DUALSENSE_CONTROLLER: "dualsense", DUALSHOCK_CONTROLLER: "dualshock3", DUALSHOCK_2_CONTROLLER: "dualshock3", DUALSHOCK_3_CONTROLLER: "dualshock3", DUALSHOCK_4_CONTROLLER: "dualshock4",
  FC_MIC_CONTROLLER: "famicom-ii", GAMECUBE_CONTROLLER: "gamecube", GBA_LAYOUT: "gba", GB_LAYOUT: "gameboy", GEN6_CONTROLLER: "genesis-6", N64_CONTROLLER: "n64",
  NES_CONTROLLER: "nes", PSX_CONTROLLER: "playstation", SAT_CONTROLLER: "saturn", SNES_CONTROLLER: "snes", VB_CONTROLLER: "virtual-boy",
  SWITCH_JOYCONS_CONTROLLER: "joycon", SWITCH_LEFT_JOYCON_CONTROLLER: "joycon", SWITCH_RIGHT_JOYCON_CONTROLLER: "joycon", SWITCH_PRO_CONTROLLER: "switch-pro",
  SWITCH_2_JOYCONS_CONTROLLER: "joycon2", SWITCH_2_LEFT_JOYCON_CONTROLLER: "joycon2", SWITCH_2_RIGHT_JOYCON_CONTROLLER: "joycon2", SWITCH_2_PRO_CONTROLLER: "switch2-pro",
  WIIU_DRC_CONTROLLER: "wiiu-gamepad", WIIU_PRO_CONTROLLER: "wiiu-pro", WII_REMOTE_CONTROLLER: "wiimote", WII_REMOTE_NUNCHUCK_CONTROLLER: "wiimote-nunchuk", XBOX_CONTROLLER: "xbox-one",
};
const controller = (platform: string) => {
  const inputs = window.Polymer.machine(platform)?.inputGroups.filter(group => !group.isAccessoryGroup).flatMap(group => group.inputs) ?? [];
  const name = inputs.map(input => CONTROLLERS[input]).find(Boolean);
  return name ? files[`../../assets/controllers/${name}.svg`] : undefined;
};
const PlatformArt = (props: { platform: string }) =>
  <Show when={controller(props.platform)} fallback={<Icon name="gamepad" tone="muted" strokeWidth={1.2} />}>{src => <img src={src()} alt="" />}</Show>;

function Chevron(props: { direction: "left" | "right"; onClick(): void }) {
  return <button type="button" class="horizon-shelf-arrow" tabIndex={-1} aria-hidden="true" data-direction={props.direction} onClick={props.onClick}>
    <svg viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
      <path d={props.direction === "left" ? "M15 5l-7 7 7 7" : "M9 5l7 7-7 7"} />
    </svg>
  </button>;
}

export function PlatformShelf(props: { onExit(): void }) {
  const shell = useShell();
  let root!: HTMLElement, track!: HTMLDivElement;
  const [platforms] = createResource(() => window.Polymer.library.games.platforms(), { initialValue: [] });
  const current = () => shell.model.libraryQuery.platforms[0] ?? null;
  const choose = (platform: string | null) => {
    shell.queryLibrary({ platforms: platform ? [platform] : [] });
    props.onExit();
  };
  const scroll = (direction: number) => track.scrollBy?.({ left: direction * track.clientWidth * .75, behavior: "smooth" });
  useInputScope(() => ({ root, navigation: true,
    hints: () => [{ action: "move", label: "Move" }, { action: "activate", label: "Select" }, { action: "back", label: "Close" }],
    handle: action => {
      if (action.type === "back" || (action.type === "move" && action.direction === "down")) { props.onExit(); return true; }
      if (action.type !== "move") return false;
      if (action.direction === "left" || action.direction === "right") {
        const cards = [...track.querySelectorAll<HTMLElement>(".horizon-shelf-card")];
        const card = cards[cards.indexOf(document.activeElement as HTMLElement) + (action.direction === "left" ? -1 : 1)];
        card?.focus();
        card?.scrollIntoView?.({ inline: "nearest", block: "nearest" });
      }
      return true;
    },
  }));
  onMount(() => requestAnimationFrame(() => {
    const card = track.querySelector<HTMLElement>("[aria-pressed='true']") ?? track.querySelector<HTMLElement>("button");
    card?.focus();
    card?.scrollIntoView?.({ inline: "center", block: "nearest" });
  }));
  return <section ref={root} class="horizon-shelf" onFocusOut={() => queueMicrotask(() => { if (root.isConnected && !root.contains(document.activeElement)) props.onExit(); })}>
    <Chevron direction="left" onClick={() => scroll(-1)} />
    <div ref={track} class="horizon-shelf-track" role="group" aria-label="Systems">
      <button type="button" class="horizon-shelf-card" aria-pressed={current() === null} onClick={() => choose(null)}>
        <span class="horizon-shelf-square horizon-shelf-all" data-select-ring="outer" aria-hidden="true"><For each={[...new Set(platforms().map(controller).filter(Boolean))].slice(0, 3)} fallback={<Icon name="gamepad" tone="muted" strokeWidth={1.4} />}>{src => <img src={src} alt="" />}</For></span>
        <span class="horizon-shelf-name">All systems</span>
      </button>
      <For each={platforms()}>{platform =>
        <button type="button" class="horizon-shelf-card" aria-pressed={current() === platform} onClick={() => choose(platform)}>
          <span class="horizon-shelf-square" data-select-ring="outer" aria-hidden="true"><PlatformArt platform={platform} /></span>
          <span class="horizon-shelf-name">{window.Polymer.machine(platform)?.name ?? platform}</span>
        </button>
      }</For>
    </div>
    <Chevron direction="right" onClick={() => scroll(1)} />
  </section>;
}
