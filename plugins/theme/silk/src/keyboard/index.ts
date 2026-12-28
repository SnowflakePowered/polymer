import type { InputAction, NavigationRouter } from "@polymer-fe/frontend/navigation";
import { TextEntry, type EntryResult, type KeyDefinition } from "@polymer-fe/frontend/text-input";
import { Overlay, type MenuStyle, type ShellScreen } from "@polymer-fe/theme-shell/menu";
import type { Cocoon } from "../theme";
import { KeyLayout } from "./layout";
import { KeyboardView } from "./view";
import "./keyboard.css";

export class Flutterkey extends Overlay {
  private entry = new TextEntry();
  private layout: KeyLayout;
  private view: KeyboardView;
  private variants: string[] = [];
  private variant = 0;
  private trigger = new Set<number>();
  private stop: () => void;
  private pasting = false;
  private lastText: string;
  private lastShift = "off";

  constructor(screen: ShellScreen, style: MenuStyle, router: NavigationRouter, host: HTMLElement,
    theme: Cocoon, layout: string, title: string, text: string, limit: number | null,
    private finish: (result: EntryResult, value: string) => void, closed: () => void, private system: boolean,
    private change?: (text: string) => void, private field?: HTMLElement | null) {
    super(screen, style, router, host, closed, system);
    this.layout = new KeyLayout(layout);
    this.entry.reset(text, limit);
    this.lastText = this.entry.text;
    this.view = new KeyboardView(title, this.entry, this.layout, system, {
      press: (row, column) => {
        this.variants = [];
        this.layout.focus(row, column);
        this.view.focus();
        this.press(this.layout.current);
      },
      accents: (row, column) => this.accents(row, column),
      variant: index => this.commitVariant(index),
      cancel: () => this.done("cancel"),
      submit: () => this.done("submit"),
      paste: () => void this.paste(),
    }, !!change, !!field);
    theme.apply(this.view.panel);
    if (change || field) this.node.style.background = "transparent";
    field?.setAttribute("data-editing", "");
    this.resize();
    this.node.append(this.view.panel);
    this.node.tabIndex = -1;
    if (system) queueMicrotask(() => this.view.panel.querySelector("input")?.focus());
    else this.node.focus();
    this.node.addEventListener("click", event => { if (event.target === this.node) this.done("cancel"); });
    this.entry.addEventListener("change", () => this.update());
    this.stop = this.entry.listen(window, result => this.done(result));
    window.addEventListener("resize", this.resize);
    if (!system) {
      window.addEventListener("keydown", this.physical, true);
      window.Polymer.input.addEventListener("input", this.triggers);
    }
  }

  private resize = () => {
    this.view.panel.style.fontSize = Math.min(this.screen.width / 640, this.screen.height / (this.field ? 360 : 364)) + "px";
    if (this.field) {
      const rect = this.field.getBoundingClientRect();
      const editor = this.view.panel.querySelector<HTMLElement>(".fk-editor")!;
      Object.assign(editor.style, { top: rect.top + "px", left: rect.left + "px", width: rect.width + "px", height: rect.height + "px" });
    }
  };

  private triggers = (event: Event) => {
    const index = (event as CustomEvent<{ index: number }>).detail.index;
    const value = window.Polymer.input.get(index)?.leftTrigger ?? 0;
    if (value < 12000) this.trigger.delete(index);
    if (value > 30000 && !this.trigger.has(index)) {
      this.trigger.add(index);
      this.panel((this.layout.page + 1) % 3);
    }
  };

  private physical = (event: KeyboardEvent) => {
    if (event.isComposing) return;
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "v") {
      if (navigator.clipboard) {
        event.preventDefault();
        void this.paste();
      } else this.view.requestPaste(text => this.entry.insert(text));
    }
    if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
      event.preventDefault();
      this.press({ command: event.key === "ArrowLeft" ? "left" : "right" });
    }
  };

  private async paste() {
    if (this.pasting) return;
    this.pasting = true;
    try {
      const text = await navigator.clipboard.readText();
      if (this.node.isConnected) this.entry.insert(text);
    } catch {
      if (this.node.isConnected) this.view.requestPaste(text => this.entry.insert(text));
    } finally {
      this.pasting = false;
    }
  }

  private update() {
    const { text, shift } = this.entry;
    if (this.lastText !== text) this.screen.feedback?.(this.lastText.length > text.length ? "delete" : "key");
    if (this.lastText !== text) this.change?.(text);
    this.lastText = text;
    this.view.update();
    if (this.lastShift !== shift) this.view.keys();
    this.lastShift = shift;
  }

  private done(result: EntryResult) {
    this.screen.feedback?.(result === "submit" ? "submit" : "back");
    this.close();
    this.finish(result, this.entry.text);
  }

  override close() {
    this.field?.removeAttribute("data-editing");
    this.stop();
    this.view.dispose();
    window.removeEventListener("resize", this.resize);
    window.removeEventListener("keydown", this.physical, true);
    window.Polymer.input.removeEventListener("input", this.triggers);
    super.close();
  }

  private panel(page: number) {
    this.screen.feedback?.("key");
    this.variants = [];
    this.layout.page = page;
    this.lastShift = this.entry.shift = "off";
    this.view.keys();
  }

  private press(key: KeyDefinition) {
    if ("command" in key) {
      if (key.command === "symbols") return this.panel(this.layout.page ? 0 : 1);
      if (key.command === "shift" && this.layout.page) return this.panel(3 - this.layout.page);
      if (key.command === "shift") this.screen.feedback?.("key");
    }
    const result = this.entry.press(key);
    if (result) this.done(result);
  }

  private accents(row: number, column: number) {
    if (row < 0) return;
    this.layout.focus(row, column);
    this.variants = this.layout.variants(this.layout.current, this.entry.shift !== "off");
    this.variant = 0;
    this.view.focus(this.variants);
    if (this.variants.length) this.screen.feedback?.("key");
  }

  private commitVariant(index: number) {
    const value = this.variants[index];
    this.variants = [];
    this.view.focus();
    if (value) this.entry.insert(value);
  }

  private choose(action: InputAction) {
    if (action.type === "activate") return this.commitVariant(this.variant);
    if (action.type === "move" && (action.direction === "left" || action.direction === "right")) {
      const size = this.variants.length;
      this.variant = (this.variant + size + (action.direction === "left" ? -1 : 1)) % size;
      this.view.focus(this.variants, this.variant);
      this.screen.feedback?.("navigate");
    } else this.commitVariant(-1);
  }

  protected handle(action: InputAction) {
    if (action.origin === "keyboard" && (action.type === "activate" || action.type === "back")) return false;
    if (this.system) {
      if (action.type === "back") this.done("cancel");
      else if (action.type === "pause" || action.type === "confirm") this.done("submit");
      else return false;
    } else if (this.variants.length) this.choose(action);
    else if (action.type === "move" && action.direction) {
      if (action.stick === "right" && (action.direction === "left" || action.direction === "right")) {
        this.press({ command: action.direction });
      } else {
        this.layout.move(action.direction);
        this.view.focus();
        this.screen.feedback?.("navigate");
      }
    } else this.command(action);
    return true;
  }

  private command(action: InputAction) {
    switch (action.type) {
      case "activate": return this.layout.row < 0 ? void this.paste() : this.press(this.layout.current);
      case "back": return this.entry.text ? this.press({ command: "backspace" }) : this.done("cancel");
      case "option": return this.press({ command: "space" });
      case "previous": return this.press({ command: "shift" });
      case "next": return this.accents(this.layout.row, this.layout.column);
      case "details": if (action.origin === "controller") this.done("cancel"); return;
      case "pause": case "confirm": return this.done("submit");
    }
  }
}
