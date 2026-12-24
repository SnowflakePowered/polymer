import { For, Show, createMemo } from "solid-js";
import type { LibraryEntry } from "@polymer-fe/frontend/library-state";
import { useShell } from "../app/shell";
import { HomeLayout, SLOTS, type Item } from "../home/layout";

const FOLDER_ICONS = [[-40, -34], [0, -34], [40, -34], [-60, 0], [-20, 0], [20, 0], [60, 0], [-40, 34], [0, 34], [40, 34]] as const;
const SYSTEM: Record<string, { name: string; icon: string }> = {
  "system:search": { name: "Search", icon: "/icons/search.png" },
  "system:settings": { name: "Settings", icon: "/icons/settings.png" },
};
const TINTS = ["#2f6fd6", "#8a3fc4", "#c2334d", "#1f9c86", "#d07a1c", "#4c8a2b", "#5a62c9", "#b03a86"];

export const gameImage = (game: LibraryEntry | undefined) => game?.icon ?? game?.artwork;
export const tint = (text: string) => TINTS[[...text].reduce((hash, char) => (hash * 31 + char.charCodeAt(0)) >>> 0, 7) % TINTS.length];

export function useItem(item: () => Item) {
  const shell = useShell();
  const game = createMemo(() => shell.game(item()));
  const name = () => HomeLayout.isFolder(item()) ? shell.home.layout.state.folders[item()!]?.name ?? ""
    : HomeLayout.isSystem(item()) ? SYSTEM[item()!].name : game()?.name ?? "";
  const image = () => HomeLayout.isSystem(item()) ? SYSTEM[item()!].icon : gameImage(game());
  return { game, name, image };
}

/** The glass sphere every home screen icon sits in, shaded by bubble.wgsl. */
export function Glass(props: { image?: string; color?: string; glass?: boolean; focused?: boolean; turn?: number }) {
  const params = () => `${props.focused ? 1 : 0} ${props.glass ? 1 : 0} ${props.image ? 1 : 0} 0`;
  return <model-viewer class="ob-glass" attr:src="/models/bubble.glb" attr:data-icon-shader="/finishes/bubble.wgsl" attr:data-icon-src={props.image}
    attr:data-icon-color={props.color ?? "#e9eef4"} attr:data-icon-params={params()} attr:field-of-view="20deg" attr:camera-orbit="0deg 90deg 71%"
    attr:orientation={`0deg 0deg ${(props.turn ?? 0).toFixed(1)}deg`} />;
}

function MiniIcon(props: { item: Item; slot: number }) {
  const { name, image } = useItem(() => props.item);
  return <span class="ob-mini" style={{ left: `${(FOLDER_ICONS[props.slot][0] + 53) / 16}rem`, top: `${(FOLDER_ICONS[props.slot][1] + 53) / 16}rem`, "background-color": tint(name()) }}>
    <Show when={image()}>{src => <img src={src()} alt="" />}</Show>
  </span>;
}

export function BubbleFace(props: { item: string; focused?: boolean; turn?: number }) {
  const shell = useShell();
  const { name, image } = useItem(() => props.item);
  const folder = () => HomeLayout.isFolder(props.item);
  return <span class="ob-face">
    <Show when={folder()}><For each={Array.from({ length: SLOTS }, (_, slot) => slot)}>{slot =>
      <Show when={shell.home.layout.slots(props.item)[slot]}>{item => <MiniIcon item={item()} slot={slot} />}</Show>}</For></Show>
    <Glass image={folder() ? undefined : image()} color={folder() ? "#dcecff" : image() ? undefined : tint(name())} glass={folder()} focused={props.focused} turn={props.turn} />
    <Show when={!folder() && !image()}><span class="ob-initial">{name().slice(0, 2)}</span></Show>
  </span>;
}
