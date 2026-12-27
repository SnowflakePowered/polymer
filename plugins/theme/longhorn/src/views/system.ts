import type { SystemData } from "../data/library";
import { Binder, GlobalBinding } from "../render/binding";
import type { Screen } from "../render/component";
import type { HelpPrompt } from "../render/help";
import { CarouselComponent, ImageGridComponent, type ListEntry, TextListComponent } from "../render/lists";
import { ThemeElement } from "../theme/model";
import { View } from "./view";

export class SystemView extends View {
  private info: ReturnType<typeof setTimeout> | undefined;

  constructor(screen: Screen, host: HTMLElement, private systems: SystemData[], cursor: number, private open: (system: SystemData) => void) {
    super(screen, host);
    this.show(cursor);
  }

  private get global() {
    return new Binder([new GlobalBinding(this.screen)]);
  }

  private get list() {
    const component = this.components.get("textlist") ?? this.components.get("imagegrid") ?? this.components.get("systemcarousel");
    return component instanceof TextListComponent || component instanceof ImageGridComponent || component instanceof CarouselComponent ? component : null;
  }

  private static fallbackTemplate() {
    const template = new ThemeElement();
    template.type = "control";
    const logo = new ThemeElement();
    logo.type = "image";
    logo.extra = 1;
    logo.properties.set("pos", [0.5, 0.5]).set("origin", [0.5, 0.5]).set("maxSize", [1, 1]).set("path", "{system:logo}");
    logo.bindings.set("path", "{system:logo}");
    template.children.push(["logo", logo]);
    return template;
  }

  private show(cursor: number) {
    const system = this.systems[cursor];
    const view = system.theme().view("system");
    if (!view) return;
    const primary = view.element("textlist", "textlist") ?? view.element("imagegrid", "imagegrid") ?? view.element("systemcarousel", "carousel");
    if (primary && primary.type !== "textlist" && !primary.child("itemTemplate")) primary.children.push(["itemTemplate", SystemView.fallbackTemplate()]);
    this.build(view, (name, element) => element.extra > 0 || element === primary || name === "systemInfo" || name === "help", system.theme().view("screen"));
    const entries: ListEntry[] = this.systems.map(item => ({ name: item.fullName, folder: false, binder: this.global.with(item) }));
    this.list?.setEntries(entries, cursor);
    this.refresh(system);
  }

  private refresh(system: SystemData) {
    this.bindExtras(this.global.with(system));
    const info = this.components.get("systemInfo");
    clearTimeout(this.info);
    if (!info || !info.bool("visible", true)) return;
    if (!info.get("alignment")) info.set("alignment", "center");
    info.set("text", `${system.count} GAMES AVAILABLE`);
    info.set("opacity", 0);
    this.info = setTimeout(() => info.set("opacity", 1), this.list?.number("systemInfoDelay", 1500) ?? 0);
  }

  get cursor() {
    return this.list?.cursor ?? 0;
  }

  protected prompts(): readonly HelpPrompt[] {
    const list = this.list;
    const directions = list instanceof ImageGridComponent ? "up/down/left/right" : list?.vertical ? "up/down" : "left/right";
    return [[directions, "system"], ["a", "select"], ["start", "menu"]];
  }

  handle(action: string, direction?: string) {
    if (action === "activate") {
      this.open(this.systems[this.cursor]);
      return true;
    }
    const list = this.list;
    if (!list) return false;
    const moved = list.step(action, direction);
    if (moved) this.swap(list.cursor);
    return moved || action === "move";
  }

  private swap(cursor: number) {
    const list = this.list;
    const system = this.systems[cursor];
    const view = system.theme().view("system");
    if (!view || !list) return;
    for (const [name, component] of this.components) {
      if (component === list || name === "help" || name.startsWith("screen:")) continue;
      component.stop(false);
      component.node.remove();
      this.components.delete(name);
      this.root.children.splice(this.root.children.indexOf(component), 1);
    }
    for (const [name, element] of view.elements) {
      if (!(element.extra > 0 || name === "systemInfo") || this.components.has(name)) continue;
      const component = this.screen.create(name, element);
      component.defaultZIndex = element.extra > 0 ? 10 : 50;
      this.components.set(name, component);
      this.root.add(component);
    }
    this.refresh(system);
  }

  dispose() {
    clearTimeout(this.info);
    super.dispose();
  }
}
