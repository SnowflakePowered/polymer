import { createSignal, flush, For } from "solid-js";
import { Motion } from "solid-motion";
import type { InputAction } from "@polymer-fe/frontend/navigation";
import type { MenuEntry } from "@polymer-fe/theme-shell/menu";
import { Panel, type PanelHost } from "./panels";
import { Radio } from "./menu-row";
import { FocusMotion } from "./motion";
import { Swipe } from "./swipe";

type Choice = Extract<MenuEntry, { kind: "choice" }>;

export class Dropdown extends Panel {
  private list!: HTMLDivElement;
  private page = createSignal({ first: 0, cursor: 0 });
  private cursor: number;
  private count: number;
  private first = 0;
  private motion: FocusMotion;
  private select!: (value: string) => void;
  private dismiss = 0;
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
    const [page] = this.page;
    const [selection, setSelection] = createSignal(entry.value);
    this.select = setSelection;
    this.mount(() => <Motion.div class="pick-list" ref={el => this.list = el}
      initial={context.theme.settings.animation_speed === "NONE" ? false : { opacity: 0, transform: "scale(0.85)" }}
      animate={{ opacity: 1, transform: "scale(1)" }} transition={{ duration: 0.16, ease: [0.4, 0, 0.2, 1] }}
      style={{ width: width + "px", left: Math.max(12 * unit, anchor.right - width) + "px",
        top: (up ? anchor.top - (40 * this.count + 4) * unit : anchor.bottom + 4 * unit) + "px",
        "transform-origin": up ? "right bottom" : "right top" }}>
      <For each={entry.choices.slice(page().first, page().first + this.count)}>{(item, offset) =>
        <div class="sheet-row" role="radio" aria-checked={item.value === selection() ? "true" : "false"}
          data-current={page().cursor === page().first + offset() ? "" : undefined}
          onClick={() => this.pick(page().first + offset())}>
          <div class="primary">{item.label}</div><Radio checked={item.value === selection()} animate={context.theme.settings.animation_speed !== "NONE"} />
        </div>
      }</For>
    </Motion.div>);
    flush();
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
      this.select(value);
      const commit = () => {
        this.close();
        this.choose(value);
      };
      if (animate) this.dismiss = setTimeout(commit, 150);
      else commit();
    });
  }

  override close() {
    this.motion.clear();
    clearTimeout(this.dismiss);
    super.close();
  }

  private draw() {
    this.first = Math.max(0, Math.min(this.cursor, Math.max(this.first, this.cursor - this.count + 1)));
    flush(() => this.page[1]({ first: this.first, cursor: this.cursor }));
    this.motion.select([(this.cursor - this.first) * 40 * parseFloat(this.node.style.fontSize)]);
    this.motion.redraw();
  }
}
