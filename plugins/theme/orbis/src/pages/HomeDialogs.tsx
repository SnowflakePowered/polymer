import { For, Show, createMemo, createSignal, onMount } from "solid-js";
import { useNavigation } from "@polymer-fe/solid/navigation";
import { platformName, useShell } from "../app/shell";
import { ActionButton, Dialog } from "../ui/controls";
import { gameImage, useItem } from "../ui/bubble";
import { HomeLayout } from "../home/layout";
import { WALLPAPERS } from "../home/wallpaper";

const RESULTS = 30;

export function WallpaperDialog(props: { page: number; onClose(): void }) {
  const layout = useShell().home.layout;
  const current = () => layout.state.pages[props.page]?.wallpaper;
  return <Dialog open title="Choose a background for the page." class="ob-wallpapers" onClose={props.onClose}>
    <div class="ob-swatches"><For each={WALLPAPERS}>{item => <button type="button" class="ob-swatch" aria-label={item.name} data-autofocus={item.id === current() || undefined}
      style={{ "background-image": `linear-gradient(170deg, ${item.sky} 0%, ${item.deep} 56%, ${item.foam} 58%, ${item.wave} 100%)` }}
      onClick={() => { layout.setWallpaper(props.page, item.id); props.onClose(); }}><Show when={item.id === current()}><span>✓</span></Show></button>}</For></div>
  </Dialog>;
}

export function BubbleMenu(props: { item: string; onClose(): void; onOpen(item: string): void; onRename(folder: string): void }) {
  const home = useShell().home;
  const { name } = useItem(() => props.item);
  const place = () => home.layout.find(props.item);
  const inFolder = () => HomeLayout.isFolder(place()?.container ?? null);
  const act = (run: () => void) => () => { props.onClose(); run(); };
  return <Dialog open title={name()} onClose={props.onClose}>
    <ActionButton icon="play" tone="cyan" label="Open" focusable data-autofocus onClick={act(() => { home.edit(false); props.onOpen(props.item); })} />
    <ActionButton tone="white" label="Move" focusable onClick={act(() => home.carry(props.item))} />
    <Show when={HomeLayout.isFolder(props.item)} fallback={<Show when={inFolder()} fallback={
      <ActionButton icon="folder" tone="white" label="Create folder" focusable onClick={() => { const at = place(); if (at) props.onRename(home.layout.wrap(at, "New folder")); }} />}>
      <ActionButton icon="folder" tone="white" label="Move out of folder" focusable onClick={act(() => { home.layout.eject(props.item); if (!home.layout.state.folders[home.folder() ?? ""]) home.enter(null); })} />
    </Show>}>
      <ActionButton icon="folder" tone="white" label="Rename folder" focusable onClick={() => props.onRename(props.item)} />
    </Show>
  </Dialog>;
}

export function FolderName(props: { folder: string; onClose(): void }) {
  const layout = useShell().home.layout;
  const [name, setName] = createSignal(layout.state.folders[props.folder]?.name ?? "");
  const save = () => { if (name().trim()) layout.rename(props.folder, name().trim()); props.onClose(); };
  return <Dialog open title="Folder name" onClose={props.onClose} buttons={<>
    <ActionButton label="Cancel" focusable onClick={props.onClose} />
    <ActionButton tone="cyan" label="OK" focusable onClick={save} />
  </>}>
    <input class="ob-input" type="text" aria-label="Folder name" maxLength={32} data-autofocus="" value={name()} onInput={event => setName(event.currentTarget.value)} onKeyDown={event => { if (event.key === "Enter") save(); }} />
  </Dialog>;
}

function SearchBody(props: { onOpen(path: string): void }) {
  const shell = useShell(), navigation = useNavigation();
  const [text, setText] = createSignal("");
  const results = createMemo(() => {
    const words = text().toLowerCase().split(/\s+/).filter(Boolean);
    return words.length ? shell.state.games.filter(game => words.every(word => game.name.toLowerCase().includes(word))).slice(0, RESULTS) : [];
  });
  let input!: HTMLInputElement;
  onMount(() => requestAnimationFrame(() => {
    input.focus();
    if (navigation.origin() === "controller") navigation.fields.open(input);
  }));
  return <>
    <input ref={input} class="ob-input" type="search" aria-label="Search" placeholder="Search titles" value={text()} onInput={event => setText(event.currentTarget.value)} />
    <Show when={text().trim() && !results().length}><p>No games match your search.</p></Show>
    <For each={results()}>{game => <button type="button" class="ob-row ob-result" onClick={() => props.onOpen(game.path)}>
      <span class="ob-result-icon"><Show when={gameImage(game)}>{src => <img src={src()} alt="" />}</Show></span>
      <span class="ob-row-text"><span>{game.name}</span><small>{platformName(game.platform)}</small></span>
    </button>}</For>
  </>;
}

export function SearchDialog(props: { open: boolean; onClose(): void; onOpen(path: string): void }) {
  return <Dialog open={props.open} title="Search" class="ob-searching" onClose={props.onClose}><SearchBody onOpen={props.onOpen} /></Dialog>;
}
