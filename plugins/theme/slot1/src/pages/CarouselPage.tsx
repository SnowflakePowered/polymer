import { For, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount, untrack } from "solid-js";
import type { LibraryEntry } from "@polymer-fe/frontend/library-state";
import { platformName, useShell } from "../app/shell";
import { ActionButton, Glyph, Icon, Page } from "../ui/controls";
import { CartStage } from "../ui/cart";
import { useNavigation } from "@polymer-fe/solid/navigation";
import { useUserInfo } from "@polymer-fe/solid/settings";

const wrap = (value: number, count: number) => ((value % count) + count) % count;

function Clock() {
  const format = () => new Date().toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const [time, setTime] = createSignal(format());
  const timer = setInterval(() => setTime(format()), 5000);
  onCleanup(() => clearInterval(timer));
  return <div class="sk-pill">{time()}</div>;
}

function Account() {
  const account = useUserInfo();
  return <Show when={account()}>{user => <div class="sk-pill sk-account"><Show when={user().avatarUrl}>{avatar => <img src={avatar()} alt="" />}</Show><span>{user().username}</span></div>}</Show>;
}

function Status() {
  const shell = useShell();
  const [players, setPlayers] = createSignal(window.Polymer.controllers.players.filter(player => player.controller).length);
  const changed = () => setPlayers(window.Polymer.controllers.players.filter(player => player.controller).length);
  window.Polymer.controllers.addEventListener("playerchange", changed);
  onCleanup(() => window.Polymer.controllers.removeEventListener("playerchange", changed));
  return <div class="sk-pill"><span>{shell.state.total}</span><Icon name="library" /><span>{players()}</span><Icon name="gamepad" /></div>;
}

function PlatformSelect() {
  const shell = useShell();
  return <div class="sk-platforms">
    <button type="button" tabIndex={-1} class="sk-platform-step" onClick={() => shell.stepPlatform(-1)}><Glyph action="previous" /></button>
    <div class="sk-pill">{shell.state.platform ? platformName(shell.state.platform) : "No platforms"}</div>
    <button type="button" tabIndex={-1} class="sk-platform-step" onClick={() => shell.stepPlatform(1)}><Glyph action="next" /></button>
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
    if (start !== undefined) return CartStage.inserting(props.game.platform, start, props.time() - start);
    return props.selected ? CartStage.pose(props.slot - props.position(), props.time(), props.turn()) : CartStage.pose(props.slot - props.position(), 0);
  });
  const orbit = createMemo(() => pose().orbit);
  const orientation = createMemo(() => pose().orientation);
  const transform = createMemo(() => `translate(${(pose().x * shell.state.unit).toFixed(1)}px, ${(pose().y * shell.state.unit).toFixed(1)}px)`);
  const size = createMemo(() => `${(CartStage.box * shell.state.unit).toFixed(1)}px`);
  const margin = createMemo(() => `${(-CartStage.box / 2 * shell.state.unit).toFixed(1)}px`);
  const layer = createMemo(() => String(200 - Math.round(pose().depth * 8)));
  return <model-viewer class="sk-cart" attr:src={model().src} {...CartStage.bindings(model(), label(), CartStage.look(props.game.path))} attr:field-of-view="20deg"
    attr:camera-orbit={orbit()} attr:orientation={orientation()} style={{ transform: transform(), "z-index": layer(), width: size(), height: size(), "margin-left": margin(), "margin-top": margin() }} onClick={() => props.onClick()} />;
}

function Search(props: { onClose(): void }) {
  const shell = useShell();
  const navigation = useNavigation();
  let input!: HTMLInputElement;
  onMount(() => requestAnimationFrame(() => {
    input.focus();
    if (navigation.origin() === "controller") navigation.fields.open(input);
  }));
  return <div class="sk-search" role="search">
    <Icon name="search" />
    <input ref={input} type="search" aria-label="Search" placeholder="Search titles" value={shell.state.search} onInput={event => shell.search(event.currentTarget.value)} />
    <button type="button" tabIndex={-1} class="sk-search-close" onClick={() => props.onClose()}><Glyph action="back" /></button>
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
  createEffect(on(() => shell.state.platform, platform => {
    const index = platform ? shell.state.selected[platform] ?? 0 : 0;
    setTarget(index);
    setPosition(index);
  }));
  onMount(() => {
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
    onCleanup(() => cancelAnimationFrame(frame));
  });
  const slots = createMemo(() => {
    if (!count()) return [];
    const center = Math.round(position()), seen = new Set<number>(), list: number[] = [];
    for (const offset of [0, -1, 1, -2, 2, -3, 3]) {
      const index = wrap(center + offset, count());
      if (seen.has(index)) continue;
      seen.add(index);
      list.push(center + offset);
    }
    return list.sort((a, b) => a - b);
  });
  const slotOf = createMemo(() => new Map(slots().map(slot => [wrap(slot, count()), slot])));
  const carts = createMemo(() => [...slotOf().keys()].sort((a, b) => a - b));
  const move = (step: number) => {
    if (!count()) return;
    setTarget(value => value + step);
    shell.select(wrap(target(), count()));
  };
  const [searching, setSearching] = createSignal(!!shell.state.search);
  const closeSearch = () => { setSearching(false); shell.search(""); };
  createEffect(on(() => shell.state.search, () => { setTarget(0); setPosition(0); }, { defer: true }));
  const play = () => { const game = selected(); if (game) void shell.open(game, "launch"); };
  const inspect = () => { const game = selected(); if (game) void shell.open(game, "inspect"); };
  const lastPlayed = () => { const at = selected() && shell.lastPlayed(selected()!.path); return at ? `Last played ${new Date(at).toLocaleDateString()}` : undefined; };
  return <Page onAction={action => {
    if (shell.state.inserting || action.stick === "right") return true;
    if (action.type === "move") { if (action.direction === "left" || action.direction === "right") move(action.direction === "left" ? -1 : 1); return true; }
    if (action.type === "previous" || action.type === "next") { shell.stepPlatform(action.type === "previous" ? -1 : 1); return true; }
    if (action.type === "activate") { play(); return true; }
    if (action.type === "details") { inspect(); return true; }
    if (action.type === "option") { setSearching(true); return true; }
    if (action.type === "back" && searching()) { closeSearch(); return true; }
    return false;
  }}>
    <div class="sk-stage">
      <For each={carts()}>{index => <Show when={games()[index]}>{game =>
        <Cart slot={slotOf().get(index)!} game={game()} position={position} time={time} turn={turn} selected={slotOf().get(index) === target()} onClick={() => { const slot = slotOf().get(index)!; if (slot === target()) play(); else move(slot - target()); }} />
      }</Show>}</For>
    </div>
    <Show when={selected()} fallback={<p class="sk-empty">{shell.state.search ? "No games match your search." : "Add a library folder in Settings to begin!"}</p>}>{game =>
      <div class="sk-focus">
        <button type="button" tabIndex={-1} class="sk-focus-name" onClick={play}><Glyph action="activate" /><Show when={game().suspended}><Icon name="pause" /></Show><span>{game().name}</span></button>
        <Show when={game().suspended} fallback={<Show when={lastPlayed()}>{text => <span class="sk-focus-meta">{text()}</span>}</Show>}>{suspended => <span class="sk-focus-meta">Suspended in {suspended().emulator} {suspended().version}</span>}</Show>
      </div>
    }</Show>
    <div class="sk-top"><div class="sk-top-group"><Clock /><Account /></div><Status /></div>
    <PlatformSelect />
    <Show when={searching()}><Search onClose={closeSearch} /></Show>
    <div class="sk-bottom">
      <ActionButton action="pause" icon="settings" label="Settings" onClick={() => shell.navigate("/settings")} />
      <ActionButton action="option" icon="search" label="Search" onClick={() => setSearching(true)} />
      <div class="sk-spacer" />
      <ActionButton action="details" icon="info" label="Inspect" onClick={inspect} />
    </div>
  </Page>;
}
