import { createEffect, createSignal, For, Show, untrack } from "solid-js";
import { Motion } from "solid-motion";
import { PluginIconCache } from "@polymer-fe/frontend/plugins";
import type { PluginPackage } from "@polymer-fe/frontend";
import type { MenuEntry, MenuFrame } from "@polymer-fe/theme-shell/menu";
import { Glyph, Hint } from "./glyph";
import { sections, symbols } from "./menu-icons";
import { BindingSource, ControllerIcon, type ControllerEntry } from "./controllers";
import { folderArtwork } from "./platforms";
import { Pods } from "./pods";
import { accents, type Cocoon } from "./theme";

type Entry = ControllerEntry & { package?: PluginPackage; checked?: boolean };
type RowProps = {
  entry: Entry; index: number; frame: MenuFrame; layout: string; theme: Cocoon; entrance?: number;
};

export function IconSamples() {
  return <span class="icon-samples">
    {["Normal", "Selected"].map(name => <span class="sample">
      <span class="sample-face"><span class="sample-art" /></span><span class="secondary">{name}</span>
    </span>)}
  </span>;
}

function RowIcon(props: { src?: string | null; item?: PluginPackage; name: string; theme?: Cocoon }) {
  const [url, setUrl] = createSignal<string>();
  createEffect(() => [props.item, props.src] as const, ([item, image]) => {
    let disposed = false;
    const src = image ?? item?.icon ?? item?.images?.[0];
    setUrl(src ?? undefined);
    if (!src && item?.loaded) void PluginIconCache.load(item.id).then(icon => {
      if (!disposed) setUrl(icon ?? undefined);
    });
    return () => { disposed = true; };
  });
  return <Show when={url()} fallback={<Glyph name={props.item?.class === "emulator" ? "gamepad" : props.item ? "grid" : props.name} theme={props.theme} />}>
    {src => <img class="glyph" style={{ "object-fit": "contain" }} src={src()} onError={() => setUrl(undefined)} />}
  </Show>;
}

function Slider(props: RowProps & { entry: Extract<MenuEntry, { kind: "slider" }> }) {
  let track!: HTMLSpanElement;
  const [drag, setDrag] = createSignal<number>();
  createEffect(() => props.frame, () => { setDrag(undefined); });
  const value = () => drag() ?? props.entry.value;
  const progress = () => (value() - props.entry.min) / (props.entry.max - props.entry.min || 1) * 100 + "%";
  const adjust = (event: MouseEvent, delta: number) => {
    event.stopPropagation();
    props.frame.adjust(props.index, delta);
  };
  return <span class="slider-controls">
    <span>{props.entry.format(value())}</span>
    <span class="increment" onClick={event => adjust(event, -1)}>−</span>
    <span class="range" onPointerDown={event => props.frame.drag(props.index, event, track, setDrag)}>
      <span ref={track} style={{ "--progress": progress() }}><span /></span>
    </span>
    <span class="increment" onClick={event => adjust(event, 1)}>+</span>
  </span>;
}

export function Radio(props: { checked: boolean; checkmark?: boolean; animate: boolean }) {
  const transition = props.animate ? { type: "spring" as const, stiffness: 1500, damping: 77.46 } : { duration: 0 };
  if (props.checkmark) return <Motion.span class="radio" initial={false} animate={{ scale: props.checked ? 1 : 0 }}
    transition={transition}><Glyph name="check" /></Motion.span>;
  return <span class="radio"><Motion.span class="dot" initial={false} animate={{ scale: props.checked ? 1 : 0 }}
    transition={transition} /></span>;
}

function Choices(props: RowProps & { entry: Extract<MenuEntry, { kind: "choice" }> }) {
  const colors = () => props.entry.label === "Accent color";
  const toggle = () => props.entry.choices.length === 2 && props.entry.choices.some(option => option.value === "true");
  const compact = () => !colors() && ("dropdown" in props.entry || props.entry.choices.length > 3 ||
    props.entry.choices.some(option => option.label.length > 11));
  const value = () => props.entry.choices.find(option => option.value === props.entry.value);
  return <Show when={!toggle()} fallback={
    <span class="toggle" data-on={props.entry.value === "true" ? "" : undefined}>
      <Motion.span class="thumb" initial={false} animate={{ x: props.entry.value === "true" ? "83.333%" : "0%" }}
        transition={props.theme.settings.animation_speed === "NONE" ? { duration: 0 } : { type: "spring", stiffness: 1500, damping: 54.22 }} />
    </span>
  }>
    <Show when={!compact()} fallback={<span class="dropdown"><span class="option" data-active="">{value()?.label}</span><Glyph name="arrow_down" /></span>}>
      <span class={colors() ? "swatches" : "segments"}>
        <For each={props.entry.choices} keyed={false}>{option => {
          const active = () => option().value === props.entry.value;
          return <span class="option" data-active={active() ? "" : undefined}
            style={{ "background-image": colors() ? "linear-gradient(180deg," + accents[option().value].join(",") + ")" : undefined }}
            onClick={event => { event.stopPropagation(); props.frame.choose(props.index, option().value); }}>
            {colors() ? active() && <Glyph name="check" /> : <>
              {active() && <span class="pill" />}<span class="option-label">{option().label}</span>
            </>}
          </span>;
        }}</For>
      </span>
    </Show>
  </Show>;
}

export function MenuRow(props: RowProps) {
  const entry = () => props.entry;
  const selected = () => props.frame.cursor === props.index;
  const label = () => entry().label;
  const section = () => sections[label()];
  const sub = () => entry().kind === "submenu" ? entry() as Extract<MenuEntry, { kind: "submenu" }> : undefined;
  const folder = () => folderArtwork(sub()?.platform ?? "");
  const name = () => sub()?.icon !== undefined ? "save" : section()?.[0] ?? symbols.find(([pattern]) => pattern.test(label()))?.[1] ?? "settings";
  const search = () => props.layout === "settings" && label() === "Search";
  const sticker = () => props.layout === "drawer" || props.layout === "context" || props.layout === "settings" && selected() && !search();
  const choice = () => entry().kind === "choice" ? entry() as Extract<MenuEntry, { kind: "choice" }> : undefined;
  const slider = () => entry().kind === "slider" ? entry() as Extract<MenuEntry, { kind: "slider" }> : undefined;
  const colors = () => label() === "Accent color";
  const pod = () => Pods.tiles().find(tile => tile.title === label())?.art;
  const body = () => <>
    <Show when={folder()} fallback={
      <Show when={entry().controller || entry().layoutId || entry().binding} fallback={
        <RowIcon name={name()} src={sub()?.icon} item={entry().package} theme={sticker() ? props.theme : undefined} />
      }><ControllerIcon entry={entry()} /></Show>
    }>{art => <span class="glyph console-folder" style={{ "background-image": 'url("' + art().background + '")' }}
      innerHTML={art().glyph} />}</Show>
    <span class="sheet-copy">
      <span class="primary">{label()}</span>
      {section()?.[1] && <span class="secondary">{section()?.[1]}</span>}
      <Show when={slider()}>{field => <Slider {...props} entry={field()} />}</Show>
      <Show when={colors() && choice()}>{field => <Choices {...props} entry={field()} />}</Show>
    </span>
    <Show when={entry().binding}>{binding => <BindingSource binding={binding()} />}</Show>
    {entry().checked !== undefined && <Radio checked={!!entry().checked} checkmark={props.layout === "drawer"}
      animate={props.theme.settings.animation_speed !== "NONE"} />}
    {props.layout === "context" && label() === "Edit" ? <Hint name="Y" />
      : entry().kind === "submenu" && props.layout !== "settings" && <Glyph name="arrow_right" />}
    <Show when={!colors() && choice()}>{field => <Choices {...props} entry={field()} />}</Show>
  </>;
  const entrance = untrack(() => props.entrance);
  const classes = () => "sheet-row" + (slider() ? " slider-row" : colors() ? " palette" :
    search() ? " search" : "");
  const attrs = {
    get class() { return classes(); },
    get "aria-label"() { return label(); },
    get role() { return entry().checked === undefined ? undefined : "radio" as const; },
    get "aria-checked"() { return entry().checked === undefined ? undefined : entry().checked ? "true" as const : "false" as const; },
    get "data-current"() { return selected() ? "" : undefined; },
    onPointerEnter: (event: PointerEvent) => { if (event.pointerType !== "touch") props.frame.hover(props.index); },
    onClick: () => props.frame.activate(props.index),
  };
  if (props.layout === "pods") return <div {...attrs} style={{ "background-image": pod() ? 'url("' + pod() + '")' : undefined }}>
    {!pod() && <Glyph name="trash" />}</div>;
  if (entrance === undefined) return <div {...attrs}>{body()}</div>;
  return <Motion.div {...attrs} initial={{ opacity: 0, x: 26, scale: 0.9 }} animate={{ opacity: 1, x: 0, scale: 1 }}
    transition={{ type: "spring", stiffness: 400, damping: 29.6, delay: 0.3 + entrance * 0.045 }}>{body()}</Motion.div>;
}
