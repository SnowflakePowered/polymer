import { For, Show, createEffect, createMemo, createSignal, onCleanup, onSettled, untrack } from "solid-js";
import type { LibraryEntry } from "@polymer-fe/frontend/library-state";
import { emulatorName } from "@polymer-fe/frontend/emulators";
import { platformName, useShell } from "../app/shell";
import { ActionButton, Glyph, Icon, Page } from "../ui/controls";
import { CartStage } from "../ui/cart";
import { usePlayers } from "@polymer-fe/solid/controllers";
import { useDeviceStatus } from "@polymer-fe/solid/device-status";
import { useNavigation } from "@polymer-fe/solid/navigation";
import { useUserInfo } from "@polymer-fe/solid/settings";
import { AppDrawer } from "./AppDrawer";

const wrap = (value: number, count: number) => ((value % count) + count) % count;

function Clock() {
  const shell = useShell();
  const [now, setNow] = createSignal(new Date());
  const timer = setInterval(() => setNow(new Date()), 1000);
  onCleanup(() => clearInterval(timer));
  const time = () => now().toLocaleTimeString([], {
    hour: shell.state.appearance.hours24 ? "2-digit" : "numeric", minute: "2-digit", second: shell.state.appearance.seconds ? "2-digit" : undefined, hour12: !shell.state.appearance.hours24,
  });
  return <div class="sk-pill">{time()}</div>;
}

function Battery() {
  const status = useDeviceStatus();
  const level = () => status().battery?.level ?? null;
  return <Show when={level() !== null}><span>{Math.round(level()! * 100)}%</span></Show>;
}

function Account() {
  const account = useUserInfo();
  return <Show when={account()}>{user => <div class="sk-pill sk-account"><Show when={user().avatarUrl}>{avatar => <img src={avatar()} alt="" />}</Show><span>{user().username}</span></div>}</Show>;
}

function Status() {
  const shell = useShell();
  const players = usePlayers();
  const connected = () => players().filter(player => player.controller).length;
  return <div class="sk-pill"><Show when={shell.state.appearance.battery}><Battery /></Show><span>{shell.state.total}</span><Icon name="library" /><span>{connected()}</span><Icon name="gamepad" /></div>;
}

function PlatformSelect() {
  const shell = useShell();
  return <div class="sk-platforms">
    <button type="button" tabindex={-1} class="sk-platform-step" onClick={() => shell.stepPlatform(-1)}><Glyph action="previous" /></button>
    <div class="sk-pill">{shell.state.platform ? platformName(shell.state.platform) : "No platforms"}</div>
    <button type="button" tabindex={-1} class="sk-platform-step" onClick={() => shell.stepPlatform(1)}><Glyph action="next" /></button>
  </div>;
}

function Cart(props: { slot: number; game: LibraryEntry; position: () => number; time: () => number; turn: () => [number, number]; selected: boolean; onClick(): void }) {
  const shell = useShell();
  const model = createMemo(() => CartStage.model(props.game.platform));
  const label = CartStage.label(shell.library, () => props.game);
  const inserted = createMemo<number | undefined>(start =>
    props.selected && shell.state.inserting === props.game.path ? start ?? untrack(props.time) : undefined);
  const pose = createMemo(() => {
    const start = inserted();
    if (start !== undefined && shell.download()) return CartStage.downloading(props.game.platform, props.time());
    if (start !== undefined) return CartStage.inserting(props.game.platform, start, props.time() - start);
    return props.selected ? CartStage.pose(props.slot - props.position(), props.time(), props.turn()) : CartStage.pose(props.slot - props.position(), 0);
  });
  const orbit = createMemo(() => pose().orbit);
  const orientation = createMemo(() => pose().orientation);
  const transform = createMemo(() => `translate(${(pose().x * shell.state.unit).toFixed(1)}px, ${(pose().y * shell.state.unit).toFixed(1)}px)`);
  const size = createMemo(() => `${(CartStage.box * shell.state.unit).toFixed(1)}px`);
  const margin = createMemo(() => `${(-CartStage.box / 2 * shell.state.unit).toFixed(1)}px`);
  const layer = createMemo(() => String(200 - Math.round(pose().depth * 8)));
  return <model-viewer class="sk-cart" src={model().src} {...CartStage.bindings(model(), label(), CartStage.look(props.game.path))} field-of-view="20deg"
    camera-orbit={orbit()} orientation={orientation()} style={{ transform: transform(), "z-index": layer(), width: size(), height: size(), "margin-left": margin(), "margin-top": margin() }} onClick={() => props.onClick()} />;
}

function Search(props: { onClose(): void }) {
  const shell = useShell();
  const navigation = useNavigation();
  let input!: HTMLInputElement;
  onSettled(() => void requestAnimationFrame(() => {
    input.focus();
    if (navigation.origin() === "controller") navigation.fields.open(input);
  }));
  return <div class="sk-search" role="search">
    <Icon name="search" />
    <input ref={input} type="search" aria-label="Search" placeholder="Search titles" value={shell.state.search} onInput={event => shell.search(event.currentTarget.value)} />
    <button type="button" tabindex={-1} class="sk-search-close" onClick={() => props.onClose()}><Glyph action="back" /></button>
  </div>;
}

export function CarouselPage() {
  const shell = useShell();
  const games = () => shell.state.games;
  const [target, setTarget] = createSignal(0);
  const [position, setPosition] = createSignal(0);
  const time = CartStage.clock();
  const turn = CartStage.turning(time, true);
  const count = () => games().length;
  const selected = () => count() ? games()[wrap(target(), count())] : undefined;
  createEffect(() => shell.state.platform, platform => {
    const index = platform ? untrack(() => shell.state.selected[platform] ?? 0) : 0;
    setTarget(index);
    setPosition(index);
  });
  onSettled(() => {
    let frame = 0, last = performance.now();
    const tick = (now: number) => {
      const delta = Math.min(0.1, (now - last) / 1000);
      last = now;
      setPosition(value => {
        const remaining = target() - value;
        return Math.abs(remaining) < 0.002 ? target() : value + remaining * (1 - Math.exp(-delta * 12));
      });
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  });
  const slots = createMemo(() => count() ? [-3, -2, -1, 0, 1, 2, 3].map(offset => Math.round(position()) + offset) : []);
  const move = (step: number) => {
    if (!count()) return;
    const next = setTarget(value => value + step);
    shell.select(wrap(next, count()));
  };
  const [searching, setSearching] = createSignal(untrack(() => !!shell.state.search));
  const [appsOpen, setAppsOpen] = createSignal(false);
  const android = window.Polymer.android;
  const closeSearch = () => { setSearching(false); shell.search(""); };
  createEffect(() => shell.state.search, () => { setTarget(0); setPosition(0); }, { defer: true });
  const play = () => { const game = selected(); if (game) void shell.open(game, "launch"); };
  const inspect = () => { const game = selected(); if (game) void shell.open(game, "inspect"); };
  const lastPlayed = () => { const at = selected() && shell.lastPlayed(selected()!.path); return at ? `Last played ${new Date(at).toLocaleDateString()}` : undefined; };
  return <Page onAction={action => {
    if (shell.state.inserting) return true;
    if (action.type === "move") { if (action.direction === "left" || action.direction === "right") move(action.direction === "left" ? -1 : 1); return true; }
    if (action.type === "previous" || action.type === "next") { shell.stepPlatform(action.type === "previous" ? -1 : 1); return true; }
    if (action.type === "activate") { play(); return true; }
    if (action.type === "details") { inspect(); return true; }
    if (action.type === "option") { setSearching(true); return true; }
    if (action.type === "back" && searching()) { closeSearch(); return true; }
    if (action.type === "back" && android) { setAppsOpen(true); return true; }
    return false;
  }}>
    <div class="sk-stage">
      <For each={slots()}>{slot => <Show when={games()[wrap(slot, count())]}>{game =>
        <Cart slot={slot} game={game()} position={position} time={time} turn={turn} selected={slot === target()} onClick={() => { if (slot === target()) play(); else move(slot - target()); }} />
      }</Show>}</For>
    </div>
    <Show when={selected()} fallback={<p class="sk-empty">{shell.state.search ? "No games match your search." : "Add a library folder in Settings to begin!"}</p>}>{game =>
      <div class="sk-focus">
        <button type="button" tabindex={-1} class="sk-focus-name" onClick={play}><Glyph action="activate" /><Show when={game().suspended}><Icon name="pause" /></Show><span>{game().name}</span></button>
        <Show when={game().suspended} fallback={<Show when={lastPlayed()}>{text => <span class="sk-focus-meta">{text()}</span>}</Show>}>{suspended => <span class="sk-focus-meta">Suspended in {emulatorName(suspended().emulator)} {suspended().version}</span>}</Show>
      </div>
    }</Show>
    <div class="sk-top"><div class="sk-top-group"><Clock /><Account /></div><Status /></div>
    <PlatformSelect />
    <Show when={searching()}><Search onClose={closeSearch} /></Show>
    <div class="sk-bottom" style={{ visibility: appsOpen() ? "hidden" : "visible" }}>
      <ActionButton action="pause" icon="settings" label="Settings" onClick={() => shell.navigate("/settings")} />
      <Show when={android}><ActionButton class="sk-apps-open" action="back" label="Apps" onClick={() => setAppsOpen(true)} /></Show>
      <ActionButton action="option" icon="search" label="Search" onClick={() => setSearching(true)} />
      <div class="sk-spacer" />
      <ActionButton action="details" icon="info" label="Inspect" onClick={inspect} />
    </div>
    <Show when={appsOpen() && android}>{api => <AppDrawer android={api()} onClose={() => setAppsOpen(false)} />}</Show>
  </Page>;
}
