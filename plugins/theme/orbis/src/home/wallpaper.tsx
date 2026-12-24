import { For } from "solid-js";

export type Wallpaper = { id: string; name: string; sky: string; deep: string; wave: string; foam: string };

export const WALLPAPERS: readonly Wallpaper[] = [
  { id: "azure", name: "Azure", sky: "#0a1a8c", deep: "#1560ff", wave: "#2f8df5", foam: "#d9fbff" },
  { id: "mist", name: "Mist", sky: "#aab8de", deep: "#c9d5f0", wave: "#dbe5f8", foam: "#ffffff" },
  { id: "ember", name: "Ember", sky: "#d8321a", deep: "#ff5a36", wave: "#ff8552", foam: "#ffd9a8" },
  { id: "cherry", name: "Cherry", sky: "#8e0718", deep: "#d3122a", wave: "#e63a48", foam: "#ffb9b4" },
  { id: "lagoon", name: "Lagoon", sky: "#054a5e", deep: "#067a94", wave: "#16a3b4", foam: "#a9f3ec" },
  { id: "wine", name: "Wine", sky: "#3a0420", deep: "#64082f", wave: "#8a2148", foam: "#e69ab2" },
  { id: "iris", name: "Iris", sky: "#2a1690", deep: "#4a30d0", wave: "#7a62ea", foam: "#d6ccff" },
  { id: "blossom", name: "Blossom", sky: "#c80f6c", deep: "#fb3a9b", wave: "#ff74b8", foam: "#ffd9ec" },
  { id: "amber", name: "Amber", sky: "#c08a00", deep: "#efbd05", wave: "#fbd74a", foam: "#fff6c4" },
  { id: "meadow", name: "Meadow", sky: "#1c6a08", deep: "#3da312", wave: "#79cb3c", foam: "#e2ffc0" },
  { id: "slate", name: "Slate", sky: "#1f2836", deep: "#3b4a5f", wave: "#5f7389", foam: "#c6d6e2" },
  { id: "onyx", name: "Onyx", sky: "#000000", deep: "#07090d", wave: "#12161d", foam: "#2b323d" },
];

export const wallpaper = (id: string | undefined) => WALLPAPERS.find(item => item.id === id) ?? WALLPAPERS[0];

const WAVES = [
  { path: "M0 300 C190 372 330 344 520 286 S820 196 960 232 V544 H0Z", from: "wave", opacity: 0.55 },
  { path: "M0 372 C230 300 420 356 610 332 S860 254 960 268 V544 H0Z", from: "wave", opacity: 0.7 },
  { path: "M0 398 C250 332 400 404 640 366 S880 300 960 318 V544 H0Z", from: "foam", opacity: 0.8 },
] as const;

export function WaveWallpaper(props: { wallpaper: Wallpaper; class?: string }) {
  return <div class={`ob-wallpaper ${props.class ?? ""}`} style={{ "background-image": `linear-gradient(180deg, ${props.wallpaper.sky} 0%, ${props.wallpaper.deep} 72%, ${props.wallpaper.wave} 100%)` }}>
    <svg viewBox="0 0 960 544" preserveAspectRatio="none" aria-hidden="true">
      <For each={WAVES}>{(wave, index) => <>
        <defs><linearGradient id={`${props.wallpaper.id}-${index()}`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stop-color={props.wallpaper[wave.from]} stop-opacity={wave.opacity} />
          <stop offset="1" stop-color={props.wallpaper.wave} stop-opacity="0" />
        </linearGradient></defs>
        <path d={wave.path} fill={`url(#${props.wallpaper.id}-${index()})`} />
      </>}</For>
    </svg>
  </div>;
}
