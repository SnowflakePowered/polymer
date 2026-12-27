import { createMemo, createSignal, For, Show } from "solid-js";
import { Motion } from "solid-motion";
import type { LibraryAchievements } from "@polymer-fe/frontend/achievements";
import type { InputAction } from "@polymer-fe/frontend/navigation";
import { BackButton, Glyph, Hint } from "./glyph";
import type { Tile } from "./library";
import { Panel, type PanelHost } from "./panels";

const tabs = ["", "Info", "Gallery", "Achievements", "Activity"];
const icons = ["grid", "info", "wallpaper", "star_outline", "clock"];
const ease: [number, number, number, number] = [0.4, 0, 0.2, 1];

function Details(props: { tile: Tile; tab: number; gallery: string; achievements: string; animate: boolean }) {
  const tile = props.tile;
  const summary = tile.description || (tile.folder ? tile.folder.slice(0, 12).map(item => item.title).join("  ·  ") : tile.title);
  const activity = tile.plays + " plays   ·   " + Math.floor(tile.seconds / 3600) + " h " + Math.floor(tile.seconds / 60) % 60 + " min";
  const expanded = () => !!props.tab;
  const current = createMemo<number>(previous => props.tab || previous || 0);
  return <Motion.div class="info-copy" initial={false}
    animate={{ height: expanded() ? "85em" : "0em", opacity: expanded() ? 1 : 0 }}
    transition={props.animate ? {
      ease, duration: expanded() ? 0.5 : 0.22,
      opacity: { ease, duration: expanded() ? 0.4 : 0.13, delay: expanded() ? 0.15 : 0 },
    } : { duration: 0 }}>
    <div class="info-sub">{current() === 1 ? tile.subtitle.toUpperCase() : tabs[current()]}</div>
    <div class="info-text">{["", summary, props.gallery, props.achievements, activity][current()]}</div>
  </Motion.div>;
}

export class Info extends Panel {
  private closing = false;
  private hide!: () => void;
  private navigate!: (action: InputAction) => void;

  constructor(context: PanelHost, tile: Tile, icon: HTMLElement, achievements: LibraryAchievements, launch: () => void) {
    super(context, "info-view");
    const animate = context.theme.settings.animation_speed !== "NONE";
    const slide = { duration: animate ? 0.3 : 0, ease };
    const gallery = [...new Set([tile.hero, tile.art, tile.logo].filter((src): src is string => !!src))];
    const [open, setOpen] = createSignal(true);
    const [tab, setTab] = createSignal(0);
    const [photo, setPhoto] = createSignal(0);
    const [completion, setCompletion] = createSignal("No achievements available");
    const image = () => tab() === 2 ? gallery[photo()] : tile.hero;
    const select = (index: number) => {
      this.screen.feedback?.("navigate");
      setTab((index + tabs.length) % tabs.length);
    };
    const cycle = (delta: number) => setPhoto(index => (index + gallery.length + delta) % gallery.length);
    const play = () => {
      if (this.closing) return;
      super.close();
      launch();
    };
    this.hide = () => animate ? setOpen(false) : super.close();
    this.navigate = action => {
      if (action.type === "activate") play();
      else if (action.type === "previous" || action.direction === "left") select(tab() - 1);
      else if (action.type === "next" || action.direction === "right") select(tab() + 1);
      else if (tab() === 2 && gallery.length) cycle(action.direction === "up" ? -1 : 1);
    };
    this.mount(() => <>
      <Motion.div class="info-background" initial={animate ? { opacity: 0 } : false} animate={{ opacity: open() ? 1 : 0 }}
        transition={{ duration: 0.4, ease }} onMotionComplete={event => { if (event.detail.target.opacity === 0) super.close(); }} />
      <Motion.div class="info-hero" initial={animate ? { y: "-100%" } : false}
        animate={{ y: open() ? "0%" : "-100%" }} transition={slide}
        onClick={() => { if (tab() === 2 && gallery.length) cycle(1); }}>
        <Show when={image()} fallback={<><div class="info-pattern" />{icon}</>}>{url => <img src={url()} />}</Show>
      </Motion.div>
      <Motion.div class="info-footer" initial={animate ? { y: "100%" } : false}
        animate={{ y: open() ? "0%" : "100%" }} transition={slide}>
        <div class="info-card">
          <div class="info-head">
            <BackButton back={() => this.close()} />
            <div class="page-title">{tile.title}</div>
            <div class="info-play" onClick={play}><Hint name="A" /><Glyph name="play" /></div>
          </div>
          <Details tile={tile} tab={tab()} animate={animate} achievements={completion()}
            gallery={gallery.length ? (photo() + 1) + " / " + gallery.length : "No artwork available"} />
        </div>
        <div class="info-tabs">
          <For each={tabs}>{(name, i) =>
            <div class="info-tab" data-active={tab() === i() && name ? "" : undefined} onClick={() => select(i())}>
              <Glyph name={icons[i()]} theme={context.theme} />
              {tab() === i() && name && <div class="tab-name">{name}</div>}
            </div>
          }</For>
        </div>
      </Motion.div>
    </>);
    if (tile.selected) void achievements.load(tile.selected.path).then(set => {
      if (set && this.node.isConnected) setCompletion(set.completion.unlocked + " of " + set.completion.total + " unlocked");
    }).catch(() => {});
  }

  override close() {
    if (this.closing) return;
    this.closing = true;
    this.hide();
  }

  protected handle(action: InputAction) {
    if (["back", "details", "pause"].includes(action.type)) this.close();
    else if (!this.closing) this.navigate(action);
    return true;
  }
}
