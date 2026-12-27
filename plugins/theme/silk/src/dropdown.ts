import type { InputAction } from "@polymer-fe/frontend/navigation";
import type { MenuEntry } from "@polymer-fe/theme-shell/menu";
import { Panel, type PanelHost } from "./panels";
import { FocusMotion, Transition } from "./motion";
import { Swipe } from "./swipe";

type Choice = Extract<MenuEntry, { kind: "choice" }>;

export class Dropdown extends Panel {
  private list = this.element("pick-list");
  private cursor: number;
  private count: number;
  private first = 0;
  private motion: FocusMotion;
  private selection = new Transition();
  private picking = false;

  constructor(context: PanelHost, anchor: DOMRect, private entry: Choice, private choose: (value: string) => void) {
    super({ ...context, closed: () => {} }, "picker");
    this.cursor = Math.max(0, entry.choices.findIndex(item => item.value === entry.value));
    const unit = parseFloat(this.node.style.fontSize);
    this.motion = new FocusMotion(String(context.theme.settings.animation_speed ?? "FAST"), ([y]) => {
      const offset = this.cursor - this.first;
      const row = this.list.children[offset] as HTMLElement;
      row.style.setProperty("--travel", y - offset * unit * 40 + "px");
    });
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
    if (this.picking) return;
    const size = this.entry.choices.length;
    this.cursor = (this.cursor + delta % size + size) % size;
    this.screen.feedback?.("navigate");
    this.draw();
  }

  private pick(index: number) {
    if (this.picking) return;
    if (this.cursor !== index) this.move(index - this.cursor);
    this.motion.afterFocus(() => {
      if (this.cursor !== index) return;
      const value = this.entry.choices[index].value;
      this.picking = true;
      const animate = value !== this.entry.value && this.context.theme.settings.animation_speed !== "NONE";
      const rows = Array.from(this.list.children) as HTMLElement[];
      const old = rows.find(row => row.getAttribute("aria-checked") === "true");
      const next = rows[index - this.first];
      old?.setAttribute("aria-checked", "false");
      next.setAttribute("aria-checked", "true");
      this.selection.run(animate ? 1500 : 0, 1, (t, elapsed) => {
        old?.style.setProperty("--dot", String(1 - t));
        next.style.setProperty("--dot", String(t));
        if (elapsed < 150) return;
        this.close();
        this.choose(value);
      });
    });
  }

  override close() {
    this.motion.clear();
    this.selection.stop();
    super.close();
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
    this.motion.select([(this.cursor - this.first) * 40 * parseFloat(this.node.style.fontSize)]);
    this.motion.redraw();
  }
}
