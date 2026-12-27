import { KEY_SYMBOLS, type KeyDefinition, type TextEntry } from "@polymer-fe/frontend/text-input";
import type { KeyLayout } from "./layout";

type Actions = {
  press(row: number, column: number): void;
  accents(row: number, column: number): void;
  variant(index: number): void;
  cancel(): void;
  paste(): void;
};

const hints: Record<string, string> = { shift: "L1", backspace: "B", symbols: "L2", space: "Y", submit: "START" };
const icons = {
  ...KEY_SYMBOLS,
  submit: "M4 12l5 5L20 6",
  caps: "M12 3l7.5 7.5H16V16H8v-5.5H4.5z M8 20h8",
  paste: "M8 5H5v16h14V5h-3M9 3h6v4H9zM9 12h6M9 16h4",
};

export class KeyboardView {
  readonly panel = this.element("flutterkey");
  private field = this.element("fk-field");
  private counter = this.element("fk-count");
  private grid = this.element("fk-grid");
  private toolbar = this.element("fk-tools");
  private paste = this.element("fk-chip", "Paste");
  private letters = this.element("fk-chip", "Accents");
  private buttons: HTMLElement[][] = [];
  private hold = 0;
  private held = false;
  private active?: HTMLElement;

  constructor(title: string, private entry: TextEntry, private layout: KeyLayout, private actions: Actions) {
    const body = this.element("fk-body");
    const header = this.element("fk-header");
    const cancel = this.element("fk-chip", "Cancel");
    cancel.prepend(this.element("fk-hint", "X"));
    cancel.addEventListener("click", actions.cancel);
    header.append(this.element("fk-title", title), this.counter, cancel);
    this.paste.prepend(this.icon("paste"));
    this.paste.addEventListener("click", actions.paste);
    this.letters.prepend(this.element("fk-hint", "RB"));
    this.letters.addEventListener("click", () => actions.accents(layout.row, layout.column));
    body.append(header, this.field, this.toolbar, this.grid);
    this.panel.append(body);
    this.update();
    this.keys();
  }

  private element(name: string, text = "") {
    const node = document.createElement("div");
    node.className = name;
    if (text) node.append(document.createTextNode(text));
    return node;
  }

  private icon(name: keyof typeof icons) {
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    const path = document.createElementNS(svg.namespaceURI, "path");
    path.setAttribute("d", icons[name]!);
    path.setAttribute("stroke", "currentColor");
    path.setAttribute("stroke-width", "2");
    path.setAttribute("stroke-linecap", "round");
    path.setAttribute("stroke-linejoin", "round");
    path.setAttribute("fill", "none");
    svg.append(path);
    return svg;
  }

  update() {
    const { text, caret, maxLength } = this.entry;
    this.counter.textContent = maxLength === null ? "" : text.length + " / " + maxLength;
    const before = this.element("fk-before");
    before.append(this.element("fk-text", text.slice(0, caret)));
    this.field.replaceChildren(before, this.element("fk-caret"), this.element("fk-after", text.slice(caret)));
  }

  requestPaste(insert: (text: string) => void) {
    if (this.field.querySelector("input")) return;
    const input = document.createElement("input");
    input.className = "fk-paste";
    input.setAttribute("placeholder", "Paste with Ctrl+V");
    input.addEventListener("input", () => {
      const text = input.value;
      input.blur();
      insert(text);
    });
    input.addEventListener("blur", () => this.update());
    this.field.replaceChildren(input);
    input.focus();
  }

  private label(button: HTMLElement, key: KeyDefinition) {
    if ("char" in key) {
      button.textContent = this.entry.label(key);
      return;
    }
    const command = key.command;
    button.setAttribute("aria-label", command);
    button.setAttribute("data-key", command);
    if (command !== "space") button.append(this.element("fk-hint", hints[command]));
    if (command === "shift" && this.layout.page) button.append(this.element("fk-label", this.layout.page === 1 ? "½" : "⅔"));
    else if (command === "shift" && this.entry.shift === "locked") button.append(this.icon("caps"));
    else if (icons[command]) button.append(this.icon(command));
    else if (command === "space") button.append(this.element("fk-hint", "Y"));
    else button.append(this.element("fk-label", key.label));
    if (command === "shift") button.toggleAttribute("data-shift", this.entry.shift !== "off");
  }

  keys() {
    this.grid.replaceChildren();
    this.buttons = this.layout.rows.map((keys, row) => {
      const line = this.element("fk-row");
      this.grid.append(line);
      return keys.map((key, column) => {
        const button = this.element("fk-key");
        button.style.gridColumn = "span " + (key.span ?? 1);
        this.label(button, key);
        button.addEventListener("click", () => {
          if (!this.held) this.actions.press(row, column);
          this.held = false;
        });
        button.addEventListener("pointerdown", () => {
          this.held = false;
          if (!this.layout.variants(key, false).length) return;
          this.hold = setTimeout(() => {
            this.held = true;
            this.actions.accents(row, column);
          }, 450);
        });
        for (const event of ["pointerup", "pointerleave", "pointercancel"]) {
          button.addEventListener(event, () => clearTimeout(this.hold));
        }
        line.append(button);
        return button;
      });
    });
    this.focus();
  }

  focus(variants: string[] = [], index = 0) {
    this.active?.removeAttribute("data-current");
    if (variants.length) {
      const options = variants.map((letter, i) => {
        const key = this.element("fk-chip fk-variant", letter);
        key.addEventListener("click", () => this.actions.variant(i));
        return key;
      });
      this.toolbar.replaceChildren(...options);
      this.active = options[index];
    } else {
      const { row, column, current } = this.layout;
      this.letters.toggleAttribute("data-muted", !this.layout.variants(current, false).length);
      this.toolbar.replaceChildren(this.paste, this.letters);
      this.active = row < 0 ? this.paste : this.buttons[row][column];
    }
    this.active.toggleAttribute("data-current", true);
  }

  dispose() {
    clearTimeout(this.hold);
  }
}
