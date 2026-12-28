import { createSignal, For } from "solid-js";
import type { InputAction } from "@polymer-fe/frontend/navigation";
import type { Cocoon } from "./theme";
import { Glyph } from "./glyph";
import { Pods } from "./pods";

export type Shortcut = "All apps" | "Home" | "Favorites" | "Main menu" | "Pods" | typeof Pods.items[number][1];

export class Dock {
  private cursor = -1;
  private top: boolean;
  readonly shape: string;
  readonly slots: { title?: Shortcut; art?: string; icon?: string; slot?: number }[];
  private selection = createSignal(-1);

  constructor(theme: Cocoon, slots: string[], private run: (name: Shortcut, slot?: number) => void,
    private changed: (name: string | undefined, index: number) => void) {
    this.top = theme.settings.dock_on_top === true;
    this.shape = String(theme.settings.dock_icon_shape ?? "CIRCLE").toUpperCase();
    const length = Math.round(theme.number("dock_icon_count", 5, 1, 5));
    this.slots = Array.from({ length }, (_, slot) => {
      const pod = Pods.tiles().find(tile => tile.id === slots[slot]);
      return { title: pod?.title as Shortcut | undefined, art: pod?.art, slot };
    });
    if (window.Polymer.android && !this.slots.some(slot => slot.title === "All games")) {
      const free = this.slots.findIndex(slot => !slot.title);
      if (free >= 0) this.slots[free] = { title: "All games", icon: "gamepad", slot: free };
      else this.slots.unshift({ title: "All games", icon: "gamepad" });
    } else if (!window.Polymer.android) {
      this.slots.unshift({ title: "All games", icon: "app_drawer" });
    }
    if (window.Polymer.android) this.slots.unshift({ title: "All apps", icon: "app_drawer" });
    this.slots.push({ title: "Pods", icon: "pods" });
  }

  View = (props: { theme: Cocoon }) => {
    const [selected] = this.selection;
    return <div class="dock surface" data-shape={this.shape} data-top={this.top ? "" : undefined}
      data-transparent={props.theme.settings.hide_dock_background === true ? "" : undefined}>
      <For each={this.slots}>{(slot, index) =>
        <div class="shortcut" aria-label={slot.title ?? "Add shortcut"} data-active={index() === selected() ? "" : undefined}
          style={{ "background-image": slot.art ? 'url("' + slot.art + '")' : undefined }}
          onClick={() => this.activate(index())}
          onContextMenu={event => { event.preventDefault(); if (slot.slot !== undefined) this.run("Pods", slot.slot); }}>
          {slot.icon && <Glyph name={slot.icon} theme={props.theme} />}
        </div>
      }</For>
    </div>;
  };

  private activate(index: number) {
    this.focus(-1);
    const title = this.slots[index].title;
    if (title) this.run(title);
    else this.run("Pods", this.slots[index].slot);
  }

  focus(index: number) {
    if (index === this.cursor) return;
    this.cursor = index;
    this.selection[1](index);
    this.changed(index < 0 ? undefined : this.slots[index].title ?? "Add shortcut", index);
  }

  handle(action: InputAction, edge: boolean) {
    const direction = action.type === "move" ? action.direction : undefined;
    if (this.cursor < 0) {
      if (!edge || direction !== (this.top ? "up" : "down")) return false;
      this.focus(0);
    } else if (action.type === "back" || direction === (this.top ? "down" : "up")) {
      this.focus(-1);
    } else if (direction === "left" || direction === "right") {
      const count = this.slots.length;
      this.focus((this.cursor + (direction === "left" ? -1 : 1) + count) % count);
    } else if (action.type === "activate" || action.type === "confirm") {
      this.activate(this.cursor);
    } else if (action.type === "option" && this.slots[this.cursor].slot !== undefined) {
      this.run("Pods", this.slots[this.cursor].slot);
    }
    return true;
  }
}
