import type { InputAction } from "@polymer-fe/frontend/navigation";
import type { Cocoon } from "./theme";

const shortcuts = [
  ["Home", "#20bb95", "M3 3h8v8H3zM13 3h8v8h-8zM3 13h8v8H3zM13 13h8v8h-8z"],
  ["All games", "#558be7", "M3 5h7l2 2h9v13H3z"],
  ["Favorites", "#f06986", "M12 2l3 6.5 7 1-5 5 1.2 7-6.2-3.3-6.2 3.3 1.2-7-5-5 7-1z"],
  ["Themes", "#9570df", "M12 2a10 10 0 100 20c4 0 0-6 4-6h2C25 16 22 2 12 2ZM6 13a1.5 1.5 0 110-3 1.5 1.5 0 010 3Zm4-5a1.5 1.5 0 110-3 1.5 1.5 0 010 3Zm6 2a1.5 1.5 0 110-3 1.5 1.5 0 010 3Z"],
  ["Main menu", "#64748b", "M3 5h18v3H3zm0 6h18v3H3zm0 6h18v3H3z"],
] as const;

export type Shortcut = typeof shortcuts[number][0];

export class Dock {
  readonly node = document.createElement("div");
  private cursor = -1;
  private buttons: HTMLElement[];
  private top: boolean;

  constructor(theme: Cocoon, private run: (name: Shortcut) => void, private changed: (name: Shortcut | undefined, index: number) => void) {
    this.node.className = "dock surface";
    this.top = theme.settings.dock_on_top === true;
    if (this.top) this.node.setAttribute("data-top", "");
    if (theme.settings.hide_dock_background === true) this.node.setAttribute("data-transparent", "");
    this.node.setAttribute("data-shape", String(theme.settings.dock_icon_shape ?? "CIRCLE").toUpperCase());
    this.buttons = shortcuts.map(([name, color, path]) => {
      const button = document.createElement("div");
      button.className = "shortcut";
      button.setAttribute("aria-label", name);
      button.addEventListener("click", () => {
        this.focus(-1);
        this.run(name);
      });
      const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
      svg.setAttribute("viewBox", "0 0 24 24");
      const icon = document.createElementNS(svg.namespaceURI, "path");
      icon.setAttribute("d", path);
      icon.setAttribute("fill-rule", "evenodd");
      icon.setAttribute("fill", "#ffffff");
      svg.append(icon);
      button.style.backgroundColor = color;
      button.append(svg);
      this.node.append(button);
      return button;
    });
  }

  focus(index: number) {
    if (index === this.cursor) return;
    this.buttons[this.cursor]?.removeAttribute("data-active");
    this.cursor = index;
    this.changed(shortcuts[index]?.[0], index);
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
      const name = shortcuts[this.cursor][0];
      this.focus(-1);
      this.run(name);
    }
    return true;
  }
}
