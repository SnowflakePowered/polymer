import { Show } from "solid-js";
import { SymbolIcon } from "./icons";
import { folderArtwork } from "./platforms";
import type { Tile } from "./library";

export function Artwork(props: { tile: Tile; class: string }) {
  const mask = () => props.tile.mask ? 'url("' + props.tile.mask + '")' : undefined;
  const folder = () => props.tile.folder && props.tile.platform ? folderArtwork(props.tile.platform) : undefined;
  return <Show when={props.tile.art} fallback={
    <Show when={folder()}>{art =>
      <div class={props.class + " console-folder"} style={{ "background-image": 'url("' + art().background + '")', "mask-image": mask() }}
        innerHTML={art().glyph} />
    }</Show>
  }>{url => <img class={props.class} src={url()} style={{ "mask-image": mask() }} />}</Show>;
}

export function TileFace(props: { tile: Tile; showTitles: boolean }) {
  const tile = props.tile;
  const art = tile.art || tile.folder && tile.platform && folderArtwork(tile.platform);
  const named = () => !!(art && !tile.art && props.showTitles);
  return <div class="face" data-standalone={tile.standalone ? "" : undefined}
    data-banner={tile.banner ? "" : undefined} data-named={named() ? "" : undefined}>
    {art ? tile.overlay
      ? <div class="art frame"><Artwork tile={tile} class="framed" /><img class="overlay" src={tile.overlay} /></div>
      : <Artwork tile={tile} class={tile.folder ? "art folder-art" : "art"} />
      : <div class="symbol" data-icon={tile.symbol}><SymbolIcon name={tile.symbol} /></div>}
    {(!art || named()) && <div class="label">{tile.title}</div>}
    {tile.favorite && <div class="badge"><SymbolIcon name="favorites" /></div>}
  </div>;
}

export function GameTile(props: {
  tile: Tile; showTitles: boolean; parent?: boolean; activate(): void; edit?(): void;
}) {
  return <div class="tile" aria-label={props.tile.title} data-parent={props.parent ? "" : undefined}
    onClick={props.activate} onContextMenu={event => { event.preventDefault(); props.edit?.(); }}>
    <TileFace tile={props.tile} showTitles={props.showTitles} />
  </div>;
}

export function DocketCard(props: { tile?: Tile; hero: boolean; heading: string }) {
  return <div class="card surface">
    <Show keyed when={props.tile}>{tile => props.hero && tile.hero
      ? <img class="cover" src={tile.hero} />
      : <Artwork tile={tile} class="icon" />}</Show>
    <div class="info">
      <div class="category">{props.tile?.subtitle ?? props.heading}</div>
      <div class="name">{props.tile?.title ?? "No games"}</div>
      {props.tile?.description && <div class="description">{props.tile.description}</div>}
      {props.tile?.folder && <div class="prompt">↓  Open folder</div>}
    </div>
  </div>;
}
