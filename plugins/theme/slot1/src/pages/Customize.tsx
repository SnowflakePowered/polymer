import { For, Show, createEffect, createSignal } from "solid-js";
import { useInputScope } from "@polymer-fe/solid/navigation";
import { CartStage, type CartLook } from "../ui/cart";
import { Slider } from "../ui/controls";
import { GameIdentity } from "./GameIdentity";
import "./customize.css";

const title = (id: string) => id ? id.split("_").map(word => word[0].toUpperCase() + word.slice(1)).join(" ") : "Default";
const colors = Object.keys(CartStage.colors);
const finishes = CartStage.finishes.map(item => item.id);
const patterns = [
  "M3 12h18M12 3v18M5 5l14 14M5 19 19 5", "M3 7h18M3 12h18M3 17h18",
  "M3 12c0-10 18-10 18 0S3 22 3 12m5 0c0 6 8 6 8 0s-8-6-8 0",
  "M3 6h18v4a2 2 0 0 0 0 4v4H3v-4a2 2 0 0 0 0-4zM15 7v2m0 3v1m0 3v1",
  "M12 2v20M2 12h20M5 5l14 14M19 5 5 19M12 7l5 5-5 5-5-5z",
  "M2 18a10 10 0 0 1 20 0M6 18a6 6 0 0 1 12 0M10 18a2 2 0 0 1 4 0",
  "M13 2Q5 7 6 13l-2-2Q1 21 12 22q12-3 6-15l-3 5z",
  "M14 2 4 14h7l-1 8 10-13h-7z", "M12 2l9 5v10l-9 5-9-5V7zM3 7l9 5 9-5M12 12v10",
  "M3 20 10 4M9 20l7-16M15 20l7-16", "M3 5q9 0 18 4M3 10q8 0 13 3M3 15q9 0 18 4",
  "M3 3h8v8H3zM11 11h9v9h-9zM16 3v3h4M3 16h3v5",
  "M4 3v11m5-8v15m6-18v14m5-8v12M4 18v2m16-17v2",
  "M12 2l2 8 8 2-8 2-2 8-2-8-8-2 8-2z",
  "M2 6q5 9 10 0 5 9 10 0M2 13q5 9 10 0 5 9 10 0",
  "M3 21V4h18v12H3m6 0V4m6 0v12M3 10h18",
];

function StyleStrip(props: { label: string; options: readonly string[]; value?: string; onChange(value?: string): void }) {
  let row!: HTMLDivElement;
  const [caption, setCaption] = createSignal<string>();
  const active = () => props.value ?? "";
  const choices = () => ["", ...props.options];
  const reveal = (button?: HTMLElement) => {
    if (!button) return;
    const rect = button.getBoundingClientRect(), bounds = row.getBoundingClientRect();
    const center = rect.left - bounds.left + rect.width / 2;
    if (center < button.offsetWidth || center > row.clientWidth - button.offsetWidth) {
      row.scrollLeft += center - row.clientWidth / 2;
    }
  };
  createEffect(active, () => {
    const frame = requestAnimationFrame(() => reveal(row.querySelector<HTMLElement>('[aria-checked="true"]') ?? undefined));
    return () => cancelAnimationFrame(frame);
  });
  useInputScope(() => ({ root: row, handle: action => {
    if (action.type !== "move" || (action.direction !== "left" && action.direction !== "right")) return false;
    const buttons = Array.from(row.querySelectorAll("button"));
    const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
    buttons[(index + (action.direction === "left" ? -1 : 1) + buttons.length) % buttons.length]?.focus();
    return true;
  } }));
  return <div class="sk-styles">
    <div class="sk-style-heading"><span class="sk-slider-label">{props.label}</span><span>{title(caption() ?? active())}</span></div>
    <div ref={row} class="sk-style-row" role="radiogroup" aria-label={props.label}>
      <For each={choices()}>{(id, index) => <button type="button" role="radio" aria-label={title(id)} aria-checked={active() === id ? "true" : "false"}
        tabindex={active() === id ? 0 : -1} style={{ "animation-delay": `${index() * 20}ms` }}
        onFocus={event => { setCaption(id); reveal(event.currentTarget); }} onBlur={() => setCaption(undefined)}
        onClick={() => props.onChange(id || undefined)}>
        <Show when={id} fallback={<svg viewBox="0 0 24 24"><path d="M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0M6 18 18 6" fill="none" stroke="currentColor" stroke-width="2" /></svg>}>
          <Show when={props.label === "Color"} fallback={<Show when={props.label === "Foil"} fallback={
            <i class="sk-finish" data-finish={id} style={{ background: samples[id] }} />
          }><svg viewBox="0 0 24 24"><path d={patterns[index()]} fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" /></svg></Show>}>
            <i style={{ background: CartStage.colors[id] }} />
          </Show>
        </Show>
      </button>}</For>
    </div>
  </div>;
}

const samples: Record<string, string> = {
  opaque: "#898e99", translucent: "linear-gradient(45deg,#667ba7,#e1e7f6)", clear: "linear-gradient(135deg,#a2d5e2,#fff,#a2d5e2)",
  glitter: "radial-gradient(circle,#fff 20%,#916aad 25%)", metallic: "linear-gradient(140deg,#333,#fff,#555)",
  flame: "linear-gradient(30deg,#fff06b,#fa4b29,#491423)", lava: "linear-gradient(60deg,#311512,#ff6414,#411613)",
  aurora: "linear-gradient(45deg,#61f3c2,#5162ec,#f098ff)", galaxy: "linear-gradient(150deg,#221549,#d379ee,#23347c)",
  pearl: "linear-gradient(145deg,#ffd9ef,#fff,#b7ece2)", ocean: "linear-gradient(50deg,#204496,#25ffed)",
  electric: "linear-gradient(125deg,#5441d2,#fff,#006fff)", neon: "linear-gradient(60deg,#33176a,#fc40ec)",
  silver: "#b9bfca", gold: "#e1b64a", black: "#202026", azo_blue: "#1548aa", cyanine: "#2bb9b0", violet: "#853dac",
  holographic: "linear-gradient(35deg,#7be1ae,#fff68f,#fa93d3,#71c7ff)", mirror: "linear-gradient(60deg,#48576f,#fff,#8996a9)",
  frosted: "#dce7ed", copper: "#bf714a",
};

export function Customize(props: { path: string; name: string; disc: boolean }) {
  const look = () => CartStage.look(props.path) ?? {};
  const change = (patch: CartLook) => CartStage.setLook(props.path, { ...look(), ...patch });
  return <>
    <GameIdentity path={props.path} name={props.name} />
    <StyleStrip label="Material" options={props.disc ? CartStage.discFinishes : finishes} value={look().finish}
      onChange={finish => change({ finish, color: finish ? look().color : undefined })} />
    <Show when={!props.disc}>
      <StyleStrip label="Color" options={colors} value={look().color}
        onChange={color => change({ color, finish: look().finish ?? (color ? "opaque" : undefined) })} />
    </Show>
    <StyleStrip label="Foil" options={CartStage.foils} value={look().foil} onChange={foil => change({ foil })} />
    <Slider label="Cover X Offset" value={look().x ?? 0} min={-0.5} max={0.5} step={0.01} onChange={x => change({ x })} />
    <Slider label="Cover Y Offset" value={look().y ?? 0} min={-0.5} max={0.5} step={0.01} onChange={y => change({ y })} />
    <Slider label="Cover Zoom" value={look().zoom ?? 1} min={0.1} max={2} step={0.01} onChange={zoom => change({ zoom })} />
    <Slider label="Cover Rotation" value={look().rotation ?? 0} min={-180} max={180} step={1} onChange={rotation => change({ rotation })} />
  </>;
}
