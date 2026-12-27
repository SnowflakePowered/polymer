import type { InputAction } from "@polymer-fe/frontend/navigation";
import type { MenuEntry } from "@polymer-fe/theme-shell/menu";
import { Panel, type PanelHost } from "./panels";
import { Swipe } from "./swipe";

type Choice = Extract<MenuEntry, { kind: "choice" }>;

export class Dropdown extends Panel {
  private list = this.element("pick-list");
  private cursor: number;
  private count: number;
  private first = 0;

  constructor(context: PanelHost, anchor: DOMRect, private entry: Choice, private choose: (value: string) => void) {
    super({ ...context, closed: () => {} }, "picker");
    this.cursor = Math.max(0, entry.choices.findIndex(item => item.value === entry.value));
    const unit = parseFloat(this.node.style.fontSize);
    const above = anchor.top - 12 * unit;
    const below = this.screen.height - anchor.bottom - 12 * unit;
    const up = below < Math.min(4, entry.choices.length) * 40 * unit && above > below;
    this.count = Math.min(entry.choices.length, Math.max(1, Math.floor((up ? above : below) / (40 * unit))));
    const width = Math.min(this.screen.width - 24 * unit, Math.max(anchor.width, Math.min(310, Math.max(...entry.choices.map(choice => choice.label.length)) * 9 + 55) * unit));
    this.list.style.width = width + "px";
    this.list.style.left = Math.max(12 * unit, anchor.right - width) + "px";
    this.list.style.top = (up ? anchor.top - (40 * this.count + 4) * unit : anchor.bottom + 4 * unit) + "px";
    this.node.append(this.list);
    this.node.addEventListener("click", event => { if (event.target === this.node) this.close(); });
    this.node.addEventListener("wheel", event => this.move(Math.sign((event as WheelEvent).deltaY)));
    new Swipe(this.list, (_, y) => this.move(-Math.sign(y) * Math.max(1, Math.round(Math.abs(y) / (40 * unit)))));
    this.screen.feedback?.("select");
    this.draw();
  }

  protected handle(action: InputAction) {
    if (action.type === "activate") this.pick(this.cursor);
    else if (action.type === "move") this.move(["up", "left"].includes(action.direction ?? "") ? -1 : 1);
    else if (["back", "pause", "confirm"].includes(action.type)) {
      this.screen.feedback?.("back");
      this.close();
    }
    return true;
  }

  private move(delta: number) {
    const size = this.entry.choices.length;
    this.cursor = (this.cursor + delta % size + size) % size;
    this.screen.feedback?.("navigate");
    this.draw();
  }

  private pick(index: number) {
    this.close();
    this.choose(this.entry.choices[index].value);
  }

  private draw() {
    this.first = Math.max(0, Math.min(this.cursor, Math.max(this.first, this.cursor - this.count + 1)));
    this.list.replaceChildren(...this.entry.choices.slice(this.first, this.first + this.count).map((item, offset) => {
      const index = this.first + offset;
      const row = this.element("sheet-row", "", () => this.pick(index));
      row.toggleAttribute("data-current", this.cursor === index);
      row.setAttribute("role", "radio");
      row.setAttribute("aria-checked", String(item.value === this.entry.value));
      row.append(this.element("primary", item.label), this.element("radio"));
      return row;
    }));
  }
}
