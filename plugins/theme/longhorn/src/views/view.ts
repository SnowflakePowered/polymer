import { ImageGridComponent } from "../render/grid";
import type { GameData } from "../data/library";
import { Binder } from "../render/binding";
import { ViewRoot } from "../render/layers";
import type { Component, Screen } from "../render/component";
import { HelpComponent, type HelpPrompt } from "../render/help";
import { ThemeElement, type ThemeView } from "../theme/model";

const zIndexDefaults: Readonly<Record<string, number>> = {
  background: 0, gamelist: 20, gamegrid: 20, systemcarousel: 40, systemInfo: 50, logo: 50, logoText: 50,
  md_image: 30, md_video: 30, md_thumbnail: 30, md_marquee: 35, md_fanart: 25, help: 50,
};

export abstract class View {
  readonly root: Component;
  protected components = new Map<string, Component>();

  constructor(protected screen: Screen, host: HTMLElement) {
    this.root = new ViewRoot(screen, "view", "view");
    this.root.set("size", [1, 1]);
    this.root.node.style.fontKerning = "none";
    this.root.node.style.fontVariantLigatures = "none";
    host.appendChild(this.root.node);
  }

  protected static zIndex(name: string, element: ThemeElement) {
    if (element.extra > 0) return 10;
    return zIndexDefaults[name] ?? (name.startsWith("md_") ? 40 : 10);
  }

  protected build(view: ThemeView, include: (name: string, element: ThemeElement) => boolean, overlay?: ThemeView) {
    this.components.forEach(component => { component.stop(false); component.node.remove(); });
    this.components.clear();
    this.root.clear();
    for (const [name, element] of view.elements) {
      if (!include(name, element)) continue;
      const component = this.screen.create(name, element);
      if (component instanceof ImageGridComponent) component.configure(view);
      component.defaultZIndex = View.zIndex(name, element);
      this.components.set(name, component);
      this.root.add(component);
    }
    const indicator = new ThemeElement();
    indicator.type = "batteryIndicator";
    const screen = new Map(overlay?.elements);
    if (!screen.get("batteryIndicator")) screen.set("batteryIndicator", indicator);
    for (const [name, element] of screen) {
      if (!element.extra && element.type !== "batteryIndicator") continue;
      const component = this.screen.create(name, element);
      component.defaultZIndex = 1e6;
      this.components.set(`screen:${name}`, component);
      this.root.add(component);
    }
    let help = this.components.get("help");
    if (!(help instanceof HelpComponent)) {
      const element = new ThemeElement();
      element.type = "helpsystem";
      help = this.screen.create("help", element);
      help.defaultZIndex = 50;
      this.components.set("help", help);
      this.root.add(help);
    }
    (help as HelpComponent).prompt(this.prompts());
  }

  protected abstract prompts(): readonly HelpPrompt[];

  protected bindExtras(binder: Binder) {
    this.components.forEach(component => { if (component.extra) component.bind(binder); });
  }

  suspend(active: boolean) {
    this.root.suspend(active);
  }

  dispose() {
    this.components.forEach(component => component.stop(false));
    this.root.node.remove();
  }

  refreshed(_game: GameData | null) {}

  abstract handle(action: string, direction?: string): boolean;
}
