import { ImageGridComponent } from "../render/grid";
import type { SystemData } from "../data/library";
import { Binder, GlobalBinding } from "../render/binding";
import type { Component, Screen } from "../render/component";
import type { HelpPrompt } from "../render/help";
import { CarouselComponent, type ListEntry, TextListComponent } from "../render/lists";
import { ThemeElement } from "../theme/model";
import { View } from "./view";

export class SystemView extends View {
  private transition = 0;
  private outgoing: Component[] = [];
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

  private static fallbackTemplate(source?: ThemeElement) {
    const template = new ThemeElement();
    template.type = "control";
    const logo = source?.clone() ?? new ThemeElement();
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
    if (primary && primary.type !== "textlist" && !primary.child("itemTemplate")) primary.children.push(["itemTemplate", SystemView.fallbackTemplate(view.element("logo", "image"))]);
    this.build(view, (name, element) => element.extra > 0 || element === primary || name === "systemInfo" || name === "help", system.theme().view("screen"));
    const entries: ListEntry[] = this.systems.map(item => ({ name: item.fullName, folder: false, binder: this.global.with(item) }));
    this.list?.setEntries(entries, cursor);
    this.refresh(system);
  }

  private refresh(system: SystemData) {
    this.bindExtras(this.global.with(system));
    const revision = ++this.revision;
    void system.games().then(() => {
      if (this.revision === revision) this.bindExtras(this.global.with(system));
    });
    this.randomize(this.root, system, revision);
    const info = this.components.get("systemInfo");
    clearTimeout(this.info);
    if (!info || !info.bool("visible", true)) return;
    if (!info.get("alignment")) info.set("alignment", "center");
    info.set("text", this.list?.bool("systemInfoCountOnly", false) ? String(system.count) : `${system.count} GAMES AVAILABLE`);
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
    if (moved) this.swap(list.cursor, direction === "left" || direction === "up" ? -1 : 1);
    return moved || action === "move";
  }

  private finishTransition() {
    cancelAnimationFrame(this.transition);
    for (const component of this.outgoing) {
      component.stop(false);
      component.node.remove();
      const index = this.root.children.indexOf(component);
      if (index >= 0) this.root.children.splice(index, 1);
    }
    this.outgoing = [];
  }

  private animate(incoming: Component[], style: string, direction: number) {
    const slide = style.includes("slide"), fade = style.includes("fade");
    if (!slide && !fade) return this.finishTransition();
    const vertical = this.list?.vertical;
    const duration = Math.max(1, this.list?.number("transitionSpeed", 500) ?? 500);
    const start = performance.now();
    const apply = (component: Component, position: number) => {
      if (slide) {
        const distance = position * direction * (vertical ? this.screen.height : this.screen.width);
        component.node.style[vertical ? "marginTop" : "marginLeft"] = distance ? `${distance}px` : "";
      }
      if (fade) component.node.style.opacity = String(component.number("opacity", 1) * (1 - Math.abs(position)));
    };
    const tick = (now: number) => {
      const t = 1 - Math.max(0, 1 - (now - start) / duration) ** 3;
      this.outgoing.forEach(component => apply(component, -t));
      incoming.forEach(component => apply(component, 1 - t));
      if (t < 1) this.transition = requestAnimationFrame(tick);
      else this.finishTransition();
    };
    tick(start);
  }

  private swap(cursor: number, direction: number) {
    const list = this.list;
    const system = this.systems[cursor];
    const view = system.theme().view("system");
    if (!view || !list) return;
    this.finishTransition();
    const incoming: Component[] = [];
    const style = list.string("defaultTransition", "instant");
    for (const [name, component] of this.components) {
      if (component === list || name === "help" || name.startsWith("screen:")) continue;
      this.components.delete(name);
      if (component.type === "screenshader" || view.element(name)?.extra === 2) {
        component.stop(false);
        component.node.remove();
        this.root.children.splice(this.root.children.indexOf(component), 1);
      } else this.outgoing.push(component);
    }
    for (const [name, element] of view.elements) {
      if (!(element.extra > 0 || name === "systemInfo") || this.components.has(name)) continue;
      const component = this.screen.create(name, element);
      component.defaultZIndex = element.extra > 0 ? 10 : 50;
      this.components.set(name, component);
      this.root.add(component);
      if (element.extra !== 2 && element.type !== "screenshader") incoming.push(component);
    }
    this.refresh(system);
    this.animate(incoming, style, direction);
  }

  private revision = 0;

  private randomize(parent: Component, system: SystemData, revision: number) {
    for (const child of parent.children) {
      if (this.outgoing.includes(child)) continue;
      const match = /^\{random(?::(\w+))?\}$/.exec(child.string("path"));
      if (match) {
        const type = child.type === "video" ? "video" : match[1] ?? "image";
        const choose = async () => {
          const path = await system.randomMedia(type, child.string("clip"));
          if (revision === this.revision) child.set(type === "video" ? "clip" : "path", path);
        };
        void choose();
        if (type === "video") child.node.addEventListener("playlistnext", choose);
      }
      this.randomize(child, system, revision);
    }
  }

  refreshed() {
    this.bindExtras(this.global.with(this.systems[this.cursor]));
  }

  dispose() {
    this.finishTransition();
    this.revision++;
    clearTimeout(this.info);
    super.dispose();
  }
}
