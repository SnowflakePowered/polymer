import { Index, Show, createEffect, createSignal, onCleanup, onMount } from "solid-js";
import type { TextInputRequest } from "@polymer-fe/frontend";
import { KEY_SYMBOLS, TextEntry, type EntryResult, type KeyCommand, type KeyDefinition, type KeyboardLayout } from "@polymer-fe/frontend/text-input";
import { FooterLegend, Glyph, OverlayPortal, useInputScope, type ActionHint, type ActionName, type GlyphName } from "../../ui";
import "./keyboard.css";

const keys = (chars: string): KeyDefinition[] => [...chars].map(char => ({ char }));
const pairs = (chars: string, shifted: string): KeyDefinition[] => [...chars].map((char, index) => ({ char, shifted: shifted[index] }));
const ROWS = [
  [...pairs("`1234567890-=", "~!@#$%^&*()_+"), { command: "backspace", label: "Backspace", span: 1.73 }],
  [{ command: "tab", label: "Tab", span: 1.06 }, ...keys("qwertyuiop"), ...pairs("[]\\", "{}|")],
  [{ command: "caps", label: "Caps", span: 1.37 }, ...keys("asdfghjkl"), ...pairs(";'", ":\""), { command: "submit", label: "Enter", span: 1.65 }],
  [{ command: "shift", label: "Shift", span: 1.94 }, ...keys("zxcvbnm"), ...pairs(",./", "<>?"), { command: "shift", label: "Shift", span: 1.94 }],
  [{ command: "space", label: "", span: 8.8 }, { command: "left" }, { command: "right" }, { command: "cancel" }],
] satisfies KeyDefinition[][];
const LAYOUT: KeyboardLayout = { letters: ROWS, symbols: ROWS };
const CONTROLS: Partial<Record<ActionName, KeyCommand>> = { back: "cancel", details: "backspace", option: "space", previous: "shift", next: "submit", confirm: "submit" };
const BADGES: Partial<Record<KeyCommand, GlyphName>> = { backspace: "x", space: "y", shift: "lb", submit: "rb" };
const HINTS: readonly ActionHint[] = [{ action: "confirm", label: "Enter", keyboard: "Enter" }, { action: "back", label: "Close", keyboard: "Esc" }];

/** The Steam Deck keyboard in its default theme, spanning the bottom of the screen for a game's text request. */
export function DeckKeyboard(props: { request: TextInputRequest; onFinish(result: EntryResult, text: string): void }) {
  const entry = new TextEntry();
  const snapshot = () => ({ text: entry.text, caret: entry.caret, shift: entry.shift, symbols: entry.symbols });
  const [state, setState] = createSignal(snapshot());
  entry.addEventListener("change", () => setState(snapshot()));
  createEffect(() => entry.reset(props.request.initialText ?? "", props.request.maxLength ?? null));
  const finish = (result: EntryResult) => props.onFinish(result, entry.text);
  const press = (key: KeyDefinition) => { const result = entry.press(key); if (result) finish(result); };
  onMount(() => onCleanup(entry.listen(window, finish)));
  let root!: HTMLDivElement;
  useInputScope(() => ({ root, overlay: true, navigation: true, hints: () => HINTS,
    initialFocus: () => root.querySelector<HTMLElement>(".vp-osk-key:not([data-command])"),
    handle: action => {
      if (action.origin === "keyboard") return action.type !== "move";
      const command = CONTROLS[action.type];
      if (command) press({ command });
      return !!command;
    } }));
  const label = (key: KeyDefinition) => { state(); return entry.label(key); };
  return <OverlayPortal><div class="vp-osk-layer"><div ref={root} class="vp-osk" role="dialog" aria-label={props.request.title || "Keyboard"}>
    <div class="vp-osk-entry">
      <div class="vp-osk-heading">
        <span class="vp-osk-title">{props.request.title || props.request.text || "Enter Text"}</span>
        <Show when={props.request.maxLength}>{max => <span class="vp-osk-count">{state().text.length} / {max()}</span>}</Show>
      </div>
      <div class="vp-osk-field" data-error={props.request.error ? "" : undefined}>
        <span>{state().text.slice(0, state().caret)}</span><span class="vp-osk-caret" /><span>{state().text.slice(state().caret)}</span>
      </div>
      <Show when={props.request.error}>{error => <p class="vp-osk-error">{error()}</p>}</Show>
    </div>
    <div class="vp-osk-board">
      <Index each={state().symbols ? LAYOUT.symbols : LAYOUT.letters}>{row => <div class="vp-osk-row">
        <Index each={row()}>{key => {
          const command = () => { const current = key(); return "command" in current ? current.command : undefined; };
          const symbol = () => command() && (key() as { label?: string }).label === undefined ? KEY_SYMBOLS[command()!] : undefined;
          const hint = () => { const current = key(); return "char" in current && state().shift === "off" ? current.shifted : undefined; };
          const badge = () => command() ? BADGES[command()!] : undefined;
          return <button type="button" class="vp-osk-key" style={{ "flex-grow": key().span ?? 1 }} data-command={command()} aria-label={command()}
            data-active={(command() === "shift" && state().shift === "once" || command() === "caps" && state().shift === "locked") || undefined}
            onClick={() => press(key())}>
            <Show when={badge()}>{name => <Glyph name={name()} />}</Show>
            <Show when={hint()}>{text => <span class="vp-osk-hint">{text()}</span>}</Show>
            <Show when={symbol()} fallback={<span class="vp-osk-label">{label(key())}</span>}>{path => <svg width="22" height="22" viewBox="0 0 24 24" fill={command() === "left" || command() === "right" ? "currentColor" : "none"} stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={path()} /></svg>}</Show>
          </button>;
        }}</Index>
      </div>}</Index>
    </div>
    <FooterLegend hints={HINTS} />
  </div></div></OverlayPortal>;
}
