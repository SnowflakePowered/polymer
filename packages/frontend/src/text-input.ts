import type { LaunchInstance, TextInputAnswer, TextInputRequest } from "./polymer";
import { systemKeyboard } from "./platform";

/** Anything that raises `textinput` events and takes their answers: a launch, or the focused text field. */
export type TextInputSource = EventTarget & Pick<LaunchInstance, "answerTextInput" | "activateInput" | "deactivateInput">;

export type KeyCommand = "shift" | "caps" | "tab" | "symbols" | "backspace" | "space" | "left" | "right" | "submit" | "cancel";
export type KeyDefinition = Readonly<{ char: string; shifted?: string; hint?: string; span?: number }> | Readonly<{ command: KeyCommand; label?: string; span?: number }>;
export type KeyRows = readonly (readonly KeyDefinition[])[];
/** An on-screen keyboard's rows for its letter page and its symbol page. */
export type KeyboardLayout = Readonly<{ letters: KeyRows; symbols: KeyRows }>;
export type EntryResult = "submit" | "cancel";

/** Stroke paths on a 24-unit grid for the keys that show a symbol instead of a label. */
export const KEY_SYMBOLS: Readonly<Partial<Record<KeyCommand, string>>> = {
  backspace: "M9 5h10a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H9l-6-7z M12 9.5l5 5 M17 9.5l-5 5",
  shift: "M12 4l7.5 7.5H16V19H8v-7.5H4.5z",
  submit: "M19 5v6a3 3 0 0 1-3 3H5 M9 10l-4 4 4 4",
  left: "M15 6l-6 6 6 6",
  right: "M9 6l6 6-6 6",
  cancel: "M3 4h18v10H3z M7 7.5h1 M11 7.5h2 M16 7.5h1 M7 10.5h10 M9 18l3 3 3-3",
};

const PHYSICAL: Readonly<Record<string, KeyCommand>> = { Enter: "submit", Escape: "cancel", Backspace: "backspace" };
const ACCEPT = ["accept", "yes", "apply"];
const REJECT = ["reject", "no"];

/**
 * Raises `textinput` for a text field picked with a controller, and writes the answer back into the field.
 * With a system keyboard the field is focused instead, which brings that keyboard up.
 */
export class FieldTextInput extends EventTarget implements TextInputSource {
  #id = 0;
  #fields = new Map<number, HTMLInputElement | HTMLTextAreaElement>();

  async open(field: HTMLInputElement | HTMLTextAreaElement) {
    const system = await systemKeyboard();
    if (!field.isConnected || [...this.#fields.values()].includes(field)) return;
    if (system) { field.focus(); return; }
    const id = ++this.#id, maxLength = Number(field.getAttribute("maxlength"));
    this.#fields.set(id, field);
    const request: TextInputRequest = {
      id, kind: "keyboard", title: field.getAttribute("aria-label") || field.getAttribute("placeholder") || "", text: field.getAttribute("placeholder") || "",
      initialText: field.value, maxLength: maxLength > 0 ? maxLength : null, error: null,
      buttons: [{ label: "OK", role: "accept" }, { label: "Cancel", role: "reject" }],
    };
    this.dispatchEvent(new CustomEvent("textinput", { detail: request }));
  }

  answerTextInput(id: number, answer: TextInputAnswer) {
    const field = this.#fields.get(id);
    this.#fields.delete(id);
    if (!field?.isConnected || answer.text == null || answer.text === field.value) return;
    field.value = answer.text;
    field.dispatchEvent(new Event("input", { bubbles: true }));
  }

  activateInput() {}
  deactivateInput() {}
}

/** Queues the `textinput` requests a launch raises and answers them in order. Fires `change`. */
export class TextInputQueue extends EventTarget {
  #pending: readonly TextInputRequest[] = [];
  #launch: TextInputSource | null = null;

  get current(): TextInputRequest | null { return this.#pending[0] ?? null; }

  /** Follows `launch`'s requests, dropping any queued for a previous launch. Returns a function that stops following. */
  watch(launch: TextInputSource | null) {
    this.#launch = launch;
    this.#pending = [];
    this.#changed();
    if (!launch) return () => {};
    const received = (event: Event) => {
      const request = (event as CustomEvent<TextInputRequest>).detail;
      this.#pending = [...this.#pending.filter(pending => pending.id !== request.id), request];
      launch.deactivateInput();
      this.#changed();
    };
    launch.addEventListener("textinput", received);
    return () => launch.removeEventListener("textinput", received);
  }

  /** Answers the current request; `resume` hands input back to the game once no request remains. */
  answer(answer: TextInputAnswer, resume: boolean) {
    const current = this.current, launch = this.#launch;
    if (!current || !launch) return;
    this.#pending = this.#pending.slice(1);
    if (!this.#pending.length && resume) launch.activateInput();
    launch.answerTextInput(current.id, answer);
    this.#changed();
  }

  /** Answers the current keyboard request with its accepting or cancelling button. */
  finish(result: EntryResult, text: string, resume: boolean) {
    const buttons = this.current?.buttons ?? [];
    const roles = result === "submit" ? ACCEPT : REJECT;
    const index = buttons.findIndex(button => button.role !== null && roles.includes(button.role));
    const button = index >= 0 ? index : result === "submit" && buttons.length ? 0 : null;
    this.answer({ button, text: result === "submit" ? text : null }, resume);
  }

  #changed() { this.dispatchEvent(new Event("change")); }
}

/** The text being typed on an on-screen keyboard: caret, shift, symbol page and length limit. Fires `change`. */
export class TextEntry extends EventTarget {
  text = "";
  caret = 0;
  shift: "off" | "once" | "locked" = "off";
  symbols = false;
  maxLength: number | null = null;

  reset(text = "", maxLength: number | null = null) {
    this.maxLength = maxLength;
    this.text = maxLength === null ? text : text.slice(0, maxLength);
    this.caret = this.text.length;
    this.shift = "off";
    this.symbols = false;
    this.#changed();
  }

  rows(layout: KeyboardLayout) { return this.symbols ? layout.symbols : layout.letters; }

  label(key: KeyDefinition) {
    if (!("char" in key)) return key.label ?? "";
    return this.shift === "off" ? key.char : key.shifted ?? key.char.toUpperCase();
  }

  insert(value: string) {
    const room = this.maxLength === null ? value.length : Math.max(0, this.maxLength - this.text.length);
    const added = value.slice(0, room);
    if (!added) return;
    this.text = this.text.slice(0, this.caret) + added + this.text.slice(this.caret);
    this.caret += added.length;
    if (this.shift === "once") this.shift = "off";
    this.#changed();
  }

  /** Applies a key; returns `submit` or `cancel` when the key finishes the entry. */
  press(key: KeyDefinition): EntryResult | null {
    if ("char" in key) {
      this.insert(this.label(key));
      return null;
    }
    if (key.command === "submit" || key.command === "cancel") return key.command;
    this.#commands[key.command]();
    this.#changed();
    return null;
  }

  /** Types physical keys into the entry until the returned function is called. Arrow keys and Tab stay with navigation. */
  listen(target: EventTarget, finished: (result: EntryResult) => void) {
    const keydown = (event: Event) => {
      const key = (event as KeyboardEvent);
      if (key.isComposing || key.ctrlKey || key.metaKey || key.altKey || key.key.startsWith("Arrow") || key.key === "Tab") return;
      const command = PHYSICAL[key.key];
      if (!command && key.key.length !== 1) return;
      event.preventDefault();
      event.stopPropagation();
      const result = command ? this.press({ command }) : (this.insert(key.key), null);
      if (result) finished(result);
    };
    target.addEventListener("keydown", keydown, { capture: true });
    return () => target.removeEventListener("keydown", keydown, { capture: true });
  }

  readonly #commands: Readonly<Record<Exclude<KeyCommand, EntryResult>, () => void>> = {
    shift: () => { this.shift = this.shift === "off" ? "once" : this.shift === "once" ? "locked" : "off"; },
    caps: () => { this.shift = this.shift === "locked" ? "off" : "locked"; },
    symbols: () => { this.symbols = !this.symbols; this.shift = "off"; },
    backspace: () => {
      if (!this.caret) return;
      this.text = this.text.slice(0, this.caret - 1) + this.text.slice(this.caret);
      this.caret--;
    },
    space: () => this.insert(" "),
    tab: () => this.insert("\t"),
    left: () => { this.caret = Math.max(0, this.caret - 1); },
    right: () => { this.caret = Math.min(this.text.length, this.caret + 1); },
  };

  #changed() { this.dispatchEvent(new Event("change")); }
}
