import { Index, Show, createEffect, createSignal, onCleanup, onMount } from "solid-js";
import type { TextInputRequest } from "@polymer-fe/frontend";
import { KEY_SYMBOLS, TextEntry, type EntryResult, type KeyCommand, type KeyDefinition, type KeyboardLayout } from "@polymer-fe/frontend/text-input";
import { FooterLegend, OverlayPortal, useInputScope, useNavigation, type ActionHint, type ActionName } from "../../ui";
import "./keyboard.css";

const keys = (chars: string): KeyDefinition[] => [...chars].map(char => ({ char }));
const ESCAPE: KeyDefinition = { command: "cancel", label: "Esc" };
const BACKSPACE: KeyDefinition = { command: "backspace", span: 1.9 };
const LAYOUT: KeyboardLayout = {
  letters: [
    [ESCAPE, ...[..."qwertyuiop"].map((char, index) => ({ char, hint: String((index + 1) % 10) })), BACKSPACE],
    [...keys("asdfghjkl"), { char: "'", shifted: "\"" }, { command: "submit", span: 2.9 }],
    [{ command: "shift", span: 1.9 }, ...keys("zxcvbnm"), { char: ",", shifted: ";" }, { char: ".", shifted: ":" }, { char: "?", shifted: "!" }, { command: "shift" }],
    [{ command: "symbols", label: "&123", span: 1.4 }, { command: "space", span: 9.5 }, { command: "left" }, { command: "right" }],
  ],
  symbols: [
    [ESCAPE, ...keys("1234567890"), BACKSPACE],
    [...keys("@#$&*()'\""), { char: "," }, { command: "submit", span: 2.9 }],
    [{ char: "~", span: 1.9 }, ...keys("%-+=/;:!?^"), { char: "\\" }],
    [{ command: "symbols", label: "abc", span: 1.4 }, { command: "space", span: 9.5 }, { command: "left" }, { command: "right" }],
  ],
};
const CONTROLS: Partial<Record<ActionName, KeyCommand>> = { back: "cancel", details: "backspace", option: "space", previous: "left", next: "right", confirm: "submit" };
const HINTS: readonly ActionHint[] = [
  { action: "details", label: "Backspace", keyboard: "Backspace" }, { action: "option", label: "Space", keyboard: "Space" }, { action: "previous", label: "Left" }, { action: "next", label: "Right" },
  { action: "confirm", label: "Done", keyboard: "Enter" }, { action: "back", label: "Close", keyboard: "Esc" },
];

/** The Windows 11 touch keyboard in its default layout, docked to the bottom of the screen for a game's text request. */
export function TouchKeyboard(props: { request: TextInputRequest; onFinish(result: EntryResult, text: string): void }) {
  const entry = new TextEntry();
  const navigation = useNavigation();
  const hints = () => navigation.origin() === "controller" ? HINTS : HINTS.filter(hint => hint.keyboard);
  const snapshot = () => ({ text: entry.text, caret: entry.caret, shift: entry.shift, symbols: entry.symbols });
  const [state, setState] = createSignal(snapshot());
  entry.addEventListener("change", () => setState(snapshot()));
  createEffect(() => entry.reset(props.request.initialText ?? "", props.request.maxLength ?? null));
  const finish = (result: EntryResult) => props.onFinish(result, entry.text);
  const press = (key: KeyDefinition) => { const result = entry.press(key); if (result) finish(result); };
  onMount(() => onCleanup(entry.listen(window, finish)));
  let root!: HTMLDivElement;
  useInputScope(() => ({ root, overlay: true, navigation: true, hints,
    initialFocus: () => root.querySelector<HTMLElement>(".mc-osk-key:not([data-command])"),
    handle: action => {
      if (action.origin === "keyboard") return action.type !== "move";
      const command = CONTROLS[action.type];
      if (command) press({ command });
      return !!command;
    } }));
  const label = (key: KeyDefinition) => { state(); return entry.label(key); };
  return <OverlayPortal><div class="mc-osk-layer"><div ref={root} class="mc-osk" role="dialog" aria-label={props.request.title || "Keyboard"}>
    <div class="mc-osk-bar">
      <span class="mc-osk-title">{props.request.title || props.request.text || "Enter text"}</span>
      <Show when={props.request.maxLength}>{max => <span class="mc-osk-count">{state().text.length}/{max()}</span>}</Show>
      <button type="button" class="mc-osk-close" tabIndex={-1} aria-label="Close" onClick={() => finish("cancel")}>
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" aria-hidden="true"><path d="M5 5l14 14 M19 5L5 19" /></svg>
      </button>
    </div>
    <div class="mc-osk-board">
      <div class="mc-osk-field" data-error={props.request.error ? "" : undefined}>
        <Show when={state().text} fallback={<><span class="mc-osk-caret" /><span class="mc-osk-placeholder">{props.request.title ? props.request.text : ""}</span></>}>
          <span>{state().text.slice(0, state().caret)}</span><span class="mc-osk-caret" /><span>{state().text.slice(state().caret)}</span>
        </Show>
      </div>
      <Show when={props.request.error}>{error => <p class="mc-osk-error">{error()}</p>}</Show>
      <Index each={state().symbols ? LAYOUT.symbols : LAYOUT.letters}>{row => <div class="mc-osk-row">
        <Index each={row()}>{key => {
          const command = () => { const current = key(); return "command" in current ? current.command : undefined; };
          const symbol = () => command() && !(key() as { label?: string }).label ? KEY_SYMBOLS[command()!] : undefined;
          const hint = () => { const current = key(); return "char" in current ? current.hint ?? current.shifted : undefined; };
          const locked = () => command() === "shift" && state().shift === "locked";
          return <button type="button" class="mc-osk-key" style={{ "flex-grow": key().span ?? 1 }} data-command={command()} aria-label={symbol() ? command() : undefined}
            data-active={command() === "shift" && state().shift !== "off" || undefined} data-locked={locked() || undefined}
            onClick={() => press(key())}>
            <Show when={hint()}>{text => <span class="mc-osk-hint">{text()}</span>}</Show>
            <Show when={symbol()} fallback={label(key())}>{path => <svg width="20" height="20" viewBox="0 0 24 24" fill={locked() ? "#1a1b1e" : "none"} stroke={locked() ? "#1a1b1e" : "#ffffff"} stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={path()} /></svg>}</Show>
          </button>;
        }}</Index>
      </div>}</Index>
    </div>
    <FooterLegend hints={hints()} />
  </div></div></OverlayPortal>;
}
