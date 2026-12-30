import { For, Show, createMemo } from "solid-js";
import type { LibraryEntry } from "@polymer-fe/frontend/library-state";
import { useShell } from "../app/shell";
import { HomeLayout, SLOTS, type Item } from "../home/layout";

const FOLDER_ICONS = [[-40, -34], [0, -34], [40, -34], [-60, 0], [-20, 0], [20, 0], [60, 0], [-40, 34], [0, 34], [40, 34]] as const;
const SYSTEM: Record<string, { name: string; icon: string }> = {
  "system:content": { name: "Content Manager", icon: "/icons/content.png" },
  "system:settings": { name: "Settings", icon: "/icons/settings.png" },
};
const PLAIN = "#e9eef4";
const TINTS = ["#2f6fd6", "#8a3fc4", "#c2334d", "#1f9c86", "#d07a1c", "#4c8a2b", "#5a62c9", "#b03a86"];

export const gameImage = (game: LibraryEntry | undefined) => game?.icon ?? game?.artwork;
export const tint = (text: string) => TINTS[[...text].reduce((hash, char) => (hash * 31 + char.charCodeAt(0)) >>> 0, 7) % TINTS.length];

export function useItem(item: () => Item) {
  const shell = useShell();
  const app = createMemo(() => shell.home.layout.application(item()));
  const game = createMemo(() => app() ? undefined : shell.game(item()));
  const name = () => HomeLayout.isFolder(item()) ? shell.home.layout.folderName(item()!)
    : app()?.label ?? SYSTEM[item()!]?.name ?? game()?.name ?? "";
  const image = () => app()?.icon || (item() === "system:settings" && shell.themes.active()?.settings) || (item() === "system:content" && shell.themes.active()?.contentManager) || SYSTEM[item()!]?.icon || gameImage(game());
  return { app, game, name, image };
}

/** The glass every home screen icon sits in, shaded by bubble.wgsl and lit from the middle of the screen, which `at` is measured from in Vita pixels. */
export function Glass(props: { image?: string; color?: string; glass?: number; turn?: number; at?: readonly [number, number] }) {
  const params = () => `${((props.at?.[0] ?? 0) / 480).toFixed(3)} ${props.glass ?? 0} ${props.image ? 1 : 0} ${((props.at?.[1] ?? 0) / 272).toFixed(3)}`;
  return <model-viewer class="ob-glass" src="/models/bubble.glb" data-icon-shader="/finishes/bubble.wgsl" data-icon-src={props.image}
    data-icon-color={props.color ?? PLAIN} data-icon-params={params()} field-of-view="20deg" camera-orbit="0deg 90deg 71%"
    orientation={`0deg 0deg ${(props.turn ?? 0).toFixed(1)}deg`} />;
}

/** A flat icon inside a folder, centered on a point in Vita pixels. */
export function MiniIcon(props: { item: Item; x: number; y: number; size: number }) {
  const { name, image } = useItem(() => props.item);
  return <span class="ob-mini" style={{ left: `${(props.x - props.size / 2) / 16}rem`, top: `${(props.y - props.size / 2) / 16}rem`, width: `${props.size / 16}rem`, height: `${props.size / 16}rem`, "background-color": image() ? PLAIN : tint(name()) }}>
    <Show when={image()}>{src => <img src={src()} alt="" />}</Show>
  </span>;
}

export function BubbleFace(props: { item: string; clear?: boolean; turn?: number; at?: readonly [number, number] }) {
  const shell = useShell();
  const { name, image } = useItem(() => props.item);
  const folder = () => HomeLayout.isFolder(props.item);
  return <span class="ob-face">
    <Glass image={folder() ? undefined : image()} color={folder() ? "#dcecff" : image() ? undefined : tint(name())} glass={folder() ? 1 : props.clear ? 0.6 : 0} turn={props.turn} at={props.at} />
    <Show when={folder()}><span class="ob-minis"><For each={Array.from({ length: SLOTS }, (_, slot) => slot)}>{slot =>
      <Show when={shell.home.layout.slots(props.item)[slot]}>{item => <MiniIcon item={item()} x={FOLDER_ICONS[slot][0] + 75} y={FOLDER_ICONS[slot][1] + 75} size={36} />}</Show>}</For></span></Show>
    <Show when={!folder() && !image()}><span class="ob-initial">{name().slice(0, 2)}</span></Show>
  </span>;
}
