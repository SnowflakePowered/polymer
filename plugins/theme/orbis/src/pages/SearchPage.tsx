import { For, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount } from "solid-js";
import { Portal } from "solid-js/web";
import { useInputScope } from "@polymer-fe/solid/navigation";
import { useTextEntry } from "@polymer-fe/solid/text-input";
import type { LibraryEntry } from "@polymer-fe/frontend/library-state";
import type { TextInputRequest } from "@polymer-fe/frontend";
import { useShell } from "../app/shell";
import { CornerButton } from "../ui/controls";
import { Keyboard, TextWell } from "../ui/keyboard";
import { gameImage, tint } from "../ui/bubble";
import { useSounds } from "../ui/sounds";
import { TouchScroll } from "../ui/scroll";

const KEY = "polymer.orbis.searched";
const RECENT = 20, SHOWN = 100;

/** Titles ranked by how closely their name matches, and the titles found or played before. */
class TitleSearch {
  private readonly signal = createSignal<readonly string[]>([]);

  constructor(private readonly playedAt: (path: string) => number) {
    void Promise.resolve(localStorage.getItem(KEY)).then(saved => this.signal[1](JSON.parse(saved ?? "[]"))).catch(error => console.warn("orbis: recent searches", error));
  }

  remember(path: string) {
    const recent = this.signal[1](paths => [path, ...paths.filter(other => other !== path)].slice(0, RECENT));
    void Promise.resolve(localStorage.setItem(KEY, JSON.stringify(recent))).catch(error => console.warn("orbis: recent searches", error));
  }

  private static rank(name: string, query: string) {
    const title = name.toLowerCase(), words = query.split(/\s+/);
    const tests = [title === query, title.startsWith(query), title.split(/[^\p{L}\p{N}]+/u).some(word => word.startsWith(query)), title.includes(query), words.every(word => title.includes(word))];
    const rank = tests.indexOf(true);
    return rank < 0 ? tests.length : rank;
  }

  recent(games: readonly LibraryEntry[]) {
    const played = games.filter(game => this.playedAt(game.path)).sort((a, b) => this.playedAt(b.path) - this.playedAt(a.path));
    const found = this.signal[0]().map(path => games.find(game => game.path === path)).filter(game => !!game);
    return [...new Set([...found, ...played])].slice(0, RECENT);
  }

  find(games: readonly LibraryEntry[], text: string) {
    const query = text.trim().toLowerCase();
    return games.map(game => ({ game, rank: TitleSearch.rank(game.name, query) })).filter(({ rank }) => rank < 5)
      .sort((a, b) => a.rank - b.rank || a.game.name.localeCompare(b.game.name)).map(({ game }) => game);
  }
}

function Typing(props: { text: string; onText(text: string): void; onDone(): void }) {
  const request: TextInputRequest = { id: 0, kind: "keyboard", title: "Search", text: "", initialText: props.text, maxLength: null, error: null, buttons: [] };
  const typing = useTextEntry(() => request, () => props.onDone());
  createEffect(() => props.onText(typing.state().text));
  return <><TextWell typing={typing} placeholder="Search titles" /><Portal><div class="ob-search-keys"><Keyboard typing={typing} /></div></Portal></>;
}

function SearchBody(props: { onClose(): void; onOpen(path: string): void }) {
  let root!: HTMLElement, list!: HTMLDivElement;
  const shell = useShell(), sounds = useSounds(), search = new TitleSearch(path => shell.lastPlayed(path));
  const [text, setText] = createSignal("");
  const [typing, setTyping] = createSignal(true);
  const [shown, setShown] = createSignal(SHOWN);
  const recent = createMemo(() => search.recent(shell.state.games));
  const results = createMemo(() => !text().trim() && recent().length ? recent() : search.find(shell.state.games, text()));
  const count = () => !text().trim() ? recent().length ? "Recent" : "All titles" : results().length === 1 ? "1 result" : `${results().length} results`;
  createEffect(on(text, () => setShown(SHOWN)));
  const more = () => { if (list.scrollTop + list.clientHeight * 2 > list.scrollHeight) setShown(rows => Math.min(rows + SHOWN, Math.max(SHOWN, results().length))); };
  const done = () => {
    setTyping(false);
    requestAnimationFrame(() => (list.querySelector<HTMLElement>(".ob-found") ?? root.querySelector<HTMLElement>(".ob-well"))?.focus());
  };
  const choose = (game: LibraryEntry) => { search.remember(game.path); props.onOpen(game.path); };
  shell.update("searching", true);
  sounds.play("dialog");
  onCleanup(() => shell.update("searching", false));
  onMount(() => { const scroll = new TouchScroll(list.parentElement!, shell.home.unit); createEffect(on(results, () => scroll.halt())); });
  useInputScope(() => ({ root, overlay: true, navigation: true, handle: action => {
    if (action.type === "back") props.onClose();
    else if (action.type === "details") setTyping(true);
    else return false;
    return true;
  } }));
  return <section ref={root} class="ob-search" role="dialog" aria-label="Search" data-typing={typing() ? "" : undefined}>
    <header class="ob-search-bar">
      <Show when={typing()} fallback={<button type="button" class="ob-well" aria-label="Search" onClick={() => setTyping(true)}><span class="ob-well-text">{text()}</span></button>}>
        <Typing text={text()} onText={setText} onDone={done} />
      </Show>
      <span class="ob-search-count">{count()}</span>
    </header>
    <div class="ob-search-view"><div ref={list} class="ob-search-list" onScroll={more}>
      <For each={results().slice(0, shown())} fallback={<Show when={text().trim()}><p>No titles match your search.</p></Show>}>{game => <button type="button" class="ob-found" onClick={() => choose(game)}>
        <span class="ob-found-icon" style={{ "background-color": tint(game.name) }}><Show when={gameImage(game)} fallback={game.name.slice(0, 2)}>{src => <img src={src()} alt="" />}</Show></span>
        <span class="ob-found-name">{game.name}</span>
      </button>}</For>
    </div></div>
    <Show when={!typing()}><CornerButton onClick={props.onClose} /></Show>
  </section>;
}

/** The list of titles matching what is typed, over the home screen. */
export function SearchPage(props: { onClose(): void; onOpen(path: string): void }) {
  return <Portal><SearchBody {...props} /></Portal>;
}

/** The glass disc in the bottom right corner which opens the search. */
export function SearchButton(props: { onClick(): void }) {
  return <button type="button" class="ob-back ob-find" tabIndex={-1} aria-label="Search" data-still="" onMouseDown={event => event.preventDefault()} onClick={props.onClick}>
    <svg viewBox="0 0 64 64"><g transform="translate(2 3)"><path d="M37 37 48 48" stroke="#000000" stroke-opacity="0.3" stroke-width="7.5" stroke-linecap="round" /><circle cx="29" cy="29" r="10.5" fill="none" stroke="#000000" stroke-opacity="0.3" stroke-width="5" /></g><path d="M37 37 48 48" stroke="#f4f4f4" stroke-width="7.5" stroke-linecap="round" /><circle cx="29" cy="29" r="10.5" fill="none" stroke="#f4f4f4" stroke-width="5" /></svg>
  </button>;
}
