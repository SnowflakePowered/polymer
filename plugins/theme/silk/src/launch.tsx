import { createSignal, Show } from "solid-js";
import { render } from "@solidjs/web";
import type { Home } from "./home";
import type { Tile } from "./library";
import type { Cocoon } from "./theme";

function LaunchSplash(props: { tile?: Tile; title: string; theme: Cocoon }) {
  const [logo, setLogo] = createSignal(props.tile?.logo);
  const [background, setBackground] = createSignal(props.tile?.hero ?? props.theme.wallpaper(false, true));
  return <div class="launch-splash">
    <Show when={background()}>{url =>
      <img class="launch-background" src={url()} onError={() => setBackground(undefined)} />
    }</Show>
    <div class="launch-shade" />
    <Show when={logo()} fallback={<div class="launch-title">{props.title || "Launching…"}</div>}>
      {url => <img class="launch-logo" src={url()} onError={() => setLogo(undefined)} />}
    </Show>
    <div class="launch-spinner" aria-hidden="true" />
  </div>;
}

export class LaunchCover {
  readonly node = document.createElement("div");
  private animations: Animation[] = [];
  private animate: boolean;
  private unmount?: () => void;

  constructor(home: Home | undefined, title: string, theme: Cocoon) {
    this.node.className = "launch-cover";
    this.node.setAttribute("role", "status");
    this.node.setAttribute("aria-label", "Launching " + title);
    theme.apply(this.node);
    this.animate = theme.settings.animation_speed !== "NONE";
    const tile = home?.current;
    this.unmount = render(() => <LaunchSplash tile={tile} title={title} theme={theme} />, this.node);
    if (!this.animate) return;
    const flash = home && this.flash(home);
    this.node.setAttribute("data-flash", "");
    queueMicrotask(() => {
      if (!this.node.isConnected) return;
      if (!flash) return this.showSplash();
      for (const echo of flash.echoes) {
        const glow = echo.animate([{ opacity: 0.7 }, { opacity: 0 }], { duration: 460 });
        const spread = echo.animate([{ transform: "scale(1)" }, { transform: "scale(1.55)" }],
          { duration: 460, easing: "cubic-bezier(0.333,0.667,0.667,1)" });
        this.animations.push(glow, spread);
      }
      this.animations.at(-1)!.onfinish = () => this.showSplash(flash.stage);
    });
  }

  private showSplash(previous?: HTMLElement) {
    this.node.removeAttribute("data-flash");
    const splash = this.node.querySelector(".launch-splash")!;
    const fade = splash.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 360, easing: "ease-in-out" });
    this.animations = [fade];
    fade.onfinish = () => {
      previous?.remove();
      this.animations = [];
    };
  }

  private flash(home: Home) {
    const stage = home.node.cloneNode(false) as HTMLElement;
    stage.style.background = "transparent";
    stage.removeAttribute("data-blur");
    const preview = home.preview();
    if (preview) this.capture(stage, preview.icon, preview.origin);
    const logo = home.node.querySelector(".logo");
    if (logo) this.capture(stage, logo.cloneNode(true) as HTMLElement, logo.getBoundingClientRect());
    const echoes = stage.querySelectorAll<HTMLElement>(".launch-art");
    if (!echoes.length) return;
    this.node.append(stage);
    return { stage, echoes };
  }

  private capture(stage: HTMLElement, artwork: HTMLElement, rect: DOMRect) {
    if (!rect.width || !rect.height) return;
    const art = document.createElement("div");
    art.className = "tile launch-art";
    art.setAttribute("data-selected", "");
    art.style.cssText = `position:absolute;left:${rect.left}px;top:${rect.top}px;width:${rect.width}px;height:${rect.height}px;--inset:0px`;
    artwork.style.width = artwork.style.height = "100%";
    art.append(artwork);
    art.style.opacity = "0";
    stage.append(art);
  }

  reveal() {
    if (!this.animate) return this.dispose();
    for (const animation of this.animations) animation.onfinish = null;
    const fade = this.node.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 360, easing: "ease-in-out" });
    this.animations.push(fade);
    fade.onfinish = () => this.dispose();
  }

  dispose() {
    for (const animation of this.animations) {
      animation.onfinish = null;
      animation.cancel();
    }
    this.unmount?.();
    this.unmount = undefined;
    this.animations = [];
    this.node.remove();
  }
}
