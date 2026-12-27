import type { InputAction } from "@polymer-fe/frontend/navigation";
import type { Cocoon } from "./theme";
import { Glyph } from "./glyph";
import { Pods } from "./pods";

export type Shortcut = "Home" | "Favorites" | "Main menu" | "Pods" | typeof Pods.items[number][1];

export class Dock {
  readonly node = document.createElement("div");
  private cursor = -1;
  private buttons: HTMLElement[];
  private top: boolean;

  constructor(theme: Cocoon, slots: string[], private run: (name: Shortcut, slot?: number) => void,
    private changed: (name: string | undefined, index: number) => void) {
    this.node.className = "dock surface";
    this.top = theme.settings.dock_on_top === true;
    if (this.top) this.node.setAttribute("data-top", "");
    if (theme.settings.hide_dock_background === true) this.node.setAttribute("data-transparent", "");
    this.node.setAttribute("data-shape", String(theme.settings.dock_icon_shape ?? "CIRCLE").toUpperCase());
    this.buttons = Array.from({ length: 7 }, (_, i) => {
      const button = document.createElement("div");
      button.className = "shortcut";
      const pod = Pods.tiles().find(tile => tile.id === slots[i - 1]);
      const title = i === 0 ? "All games" : i === 6 ? "Pods" : pod?.title;
      button.setAttribute("aria-label", title ?? "Add shortcut");
      if (i === 0 || i === 6) button.append(Glyph.icon(i ? "pods" : "app_drawer", theme));
      else if (pod) button.style.backgroundImage = 'url("' + pod.art + '")';
      button.addEventListener("click", () => {
        this.focus(-1);
        if (title) this.run(title as Shortcut);
        else this.run("Pods", i - 1);
      });
      button.addEventListener("contextmenu", e => {
        e.preventDefault();
        if (i > 0 && i < 6) this.run("Pods", i - 1);
      });
      this.node.append(button);
      return button;
    });
  }

  focus(index: number) {
    if (index === this.cursor) return;
    this.buttons[this.cursor]?.removeAttribute("data-active");
    this.cursor = index;
    this.changed(this.buttons[index]?.getAttribute("aria-label") ?? undefined, index);
    this.buttons[index]?.setAttribute("data-active", "");
  }

  handle(action: InputAction, edge: boolean) {
    const direction = action.type === "move" ? action.direction : undefined;
    if (this.cursor < 0) {
      if (!edge || direction !== (this.top ? "up" : "down")) return false;
      this.focus(0);
    } else if (action.type === "back" || direction === (this.top ? "down" : "up")) {
      this.focus(-1);
    } else if (direction === "left" || direction === "right") {
      const count = this.buttons.length;
      this.focus((this.cursor + (direction === "left" ? -1 : 1) + count) % count);
    } else if (action.type === "activate" || action.type === "confirm") {
      this.buttons[this.cursor].click();
    } else if (action.type === "option" && this.cursor > 0 && this.cursor < 6) {
      this.run("Pods", this.cursor - 1);
    }
    return true;
  }
}
