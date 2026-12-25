import { For } from "solid-js";

export type Wallpaper = { id: string; name: string; base: string; crest: string };

/** The waves the Vita offers, in its order. */
export const WALLPAPERS: readonly Wallpaper[] = [
  { id: "azure", name: "Azure", base: "#010bd9", crest: "#2e9cf1" },
  { id: "mist", name: "Mist", base: "#d5ddf5", crest: "#dde1f8" },
  { id: "ember", name: "Ember", base: "#fc4340", crest: "#feb065" },
  { id: "cherry", name: "Cherry", base: "#cd0e21", crest: "#e91234" },
  { id: "lagoon", name: "Lagoon", base: "#06719d", crest: "#02b4c6" },
  { id: "wine", name: "Wine", base: "#360017", crest: "#840235" },
  { id: "sky", name: "Sky", base: "#3356f3", crest: "#bac8f5" },
  { id: "deep", name: "Deep sea", base: "#02355c", crest: "#043d69" },
  { id: "blossom", name: "Blossom", base: "#fd2897", crest: "#fcacd8" },
  { id: "amber", name: "Amber", base: "#f0cb00", crest: "#f6f020" },
  { id: "onyx", name: "Onyx", base: "#000000", crest: "#020202" },
  { id: "iris", name: "Iris", base: "#331399", crest: "#6f5bcd" },
  { id: "midnight", name: "Midnight", base: "#021457", crest: "#0619d7" },
  { id: "sunset", name: "Sunset", base: "#fde756", crest: "#fb5d3a" },
  { id: "coral", name: "Coral", base: "#eb786c", crest: "#fea696" },
  { id: "mint", name: "Mint", base: "#0cc9b5", crest: "#91e5d8" },
  { id: "aqua", name: "Aqua", base: "#00aee0", crest: "#00cce4" },
  { id: "violet", name: "Violet", base: "#160036", crest: "#6605ab" },
  { id: "shell", name: "Shell", base: "#c0a8ac", crest: "#edc9cc" },
  { id: "cocoa", name: "Cocoa", base: "#544746", crest: "#70595c" },
  { id: "orchid", name: "Orchid", base: "#aa08cf", crest: "#e51ed2" },
  { id: "rose", name: "Rose", base: "#e20d67", crest: "#f450ad" },
  { id: "lilac", name: "Lilac", base: "#c28fdb", crest: "#dcadec" },
  { id: "meadow", name: "Meadow", base: "#2a9c00", crest: "#96e115" },
  { id: "turquoise", name: "Turquoise", base: "#00b0d5", crest: "#19d2df" },
  { id: "snow", name: "Snow", base: "#e7e7e7", crest: "#d7d6d9" },
  { id: "cloud", name: "Cloud", base: "#86b2ed", crest: "#bddbf9" },
  { id: "lime", name: "Lime", base: "#adca30", crest: "#e6ffe0" },
  { id: "sage", name: "Sage", base: "#57694e", crest: "#c2c5b7" },
  { id: "mineral", name: "Mineral", base: "#6f9ea3", crest: "#b6d8ec" },
  { id: "slate", name: "Slate", base: "#5f677a", crest: "#c6ccce" },
];

export const wallpaper = (id: string | undefined) => WALLPAPERS.find(item => item.id === id) ?? WALLPAPERS[0];

const mix = (color: string, other: string, amount: number) => `#${[1, 3, 5].map(at => {
  const from = parseInt(color.slice(at, at + 2), 16), to = parseInt(other.slice(at, at + 2), 16);
  return Math.round(from + (to - from) * amount).toString(16).padStart(2, "0");
}).join("")}`;

/** A wallpaper as the background picker shows it: one swell across a flat color. */
export function WaveSwatch(props: { wallpaper: Wallpaper }) {
  const gradient = () => `swatch-${props.wallpaper.id}`;
  return <svg viewBox="0 0 160 90" aria-hidden="true">
    <defs><linearGradient id={gradient()} x1="0" y1="0" x2="1" y2="0">
      <stop offset="0" stop-color={mix(props.wallpaper.base, props.wallpaper.crest, 0.4)} />
      <stop offset="1" stop-color={props.wallpaper.crest} />
    </linearGradient></defs>
    <rect width="160" height="90" fill={props.wallpaper.base} />
    <path d="M0 61 C44 69 62 50 88 39 S138 24 160 30 V90 H0Z" fill={`url(#${gradient()})`} />
  </svg>;
}

const WAVES = [
  { path: "M0 300 C190 372 330 344 520 286 S820 196 960 232 V544 H0Z", from: "wave", opacity: 0.55 },
  { path: "M0 372 C230 300 420 356 610 332 S860 254 960 268 V544 H0Z", from: "wave", opacity: 0.7 },
  { path: "M0 398 C250 332 400 404 640 366 S880 300 960 318 V544 H0Z", from: "foam", opacity: 0.8 },
] as const;

export function WaveWallpaper(props: { wallpaper: Wallpaper; class?: string }) {
  const sky = () => mix("#000000", props.wallpaper.base, 0.65);
  const colors = () => ({ wave: props.wallpaper.crest, foam: mix(props.wallpaper.crest, "#ffffff", 0.7) });
  return <div class={`ob-wallpaper ${props.class ?? ""}`} style={{ "background-image": `linear-gradient(180deg, ${sky()} 0%, ${mix(props.wallpaper.base, props.wallpaper.crest, 0.35)} 72%, ${props.wallpaper.crest} 100%)` }}>
    <svg viewBox="0 0 960 544" preserveAspectRatio="none" aria-hidden="true">
      <For each={WAVES}>{(wave, index) => <>
        <defs><linearGradient id={`${props.wallpaper.id}-${index()}`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stop-color={colors()[wave.from]} stop-opacity={wave.opacity} />
          <stop offset="1" stop-color={props.wallpaper.crest} stop-opacity="0" />
        </linearGradient></defs>
        <path d={wave.path} fill={`url(#${props.wallpaper.id}-${index()})`} />
      </>}</For>
    </svg>
  </div>;
}
