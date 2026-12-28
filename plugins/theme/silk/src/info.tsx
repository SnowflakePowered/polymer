import { createMemo, createSignal, For, onCleanup, onSettled, Show } from "solid-js";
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
  private entrance: Animation[] = [];
  private navigate!: (action: InputAction) => void;

  constructor(context: PanelHost, tile: Tile, icon: HTMLElement, achievements: LibraryAchievements, launch: () => void) {
    super(context, "info-view");
    const animate = context.theme.settings.animation_speed !== "NONE";
    let background!: HTMLElement, hero!: HTMLElement, footer!: HTMLElement;
    const gallery = [...new Set([tile.hero, tile.art, tile.logo].filter((src): src is string => !!src))];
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
    this.navigate = action => {
      if (action.type === "activate") play();
      else if (action.type === "previous" || action.direction === "left") select(tab() - 1);
      else if (action.type === "next" || action.direction === "right") select(tab() + 1);
      else if (tab() === 2 && gallery.length) cycle(action.direction === "up" ? -1 : 1);
    };
    this.mount(() => {
      onSettled(() => {
        if (!animate) return;
        const easing = "cubic-bezier(" + ease.join(",") + ")";
        const slide = (node: HTMLElement, offset: number) => node.animate(
          [{ transform: "translateY(" + offset + "%)" }, { transform: "translateY(0%)" }],
          { duration: 300, easing, fill: "both" });
        this.entrance = [
          background.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 400, easing, fill: "both" }),
          slide(hero, -100), slide(footer, 100),
        ];
      });
      onCleanup(() => {
        for (const animation of this.entrance) animation.cancel();
        this.entrance = [];
      });
      return <>
        <div class="info-background" ref={el => background = el} />
        <div class="info-hero" ref={el => hero = el}
          onClick={() => { if (tab() === 2 && gallery.length) cycle(1); }}>
          <Show when={image()} fallback={<><div class="info-pattern" />{icon}</>}>{url => <img src={url()} />}</Show>
        </div>
        <div class="info-footer" ref={el => footer = el}>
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
        </div>
      </>;
    });
    if (tile.selected) void achievements.load(tile.selected.path).then(set => {
      if (set && this.node.isConnected) setCompletion(set.completion.unlocked + " of " + set.completion.total + " unlocked");
    }).catch(() => {});
  }

  override close() {
    if (this.closing) return;
    this.closing = true;
    if (!this.entrance.length) return super.close();
    for (const animation of this.entrance) animation.reverse();
    this.entrance[0].onfinish = () => super.close();
  }

  protected handle(action: InputAction) {
    if (["back", "details", "pause"].includes(action.type)) this.close();
    else if (!this.closing) this.navigate(action);
    return true;
  }
}
