import { Index, Show, createEffect, createSignal, onCleanup, onMount } from "solid-js";
import type { TextInputRequest } from "@polymer-fe/frontend";
import { KEY_SYMBOLS, TextEntry, type EntryResult, type KeyCommand, type KeyDefinition, type KeyboardLayout } from "@polymer-fe/frontend/text-input";
import { ActionHints, ButtonGlyph, OverlayPortal, useInputScope, useNavigation, useTone, type ActionHint, type ActionName, type ButtonName } from "../../ui";
import "./SoftwareKeyboard.css";

const keys = (chars: string): KeyDefinition[] => [...chars].map(char => ({ char }));
const LAYOUT: KeyboardLayout = {
  letters: [
    keys("1234567890-"), keys("qwertyuiop/"), keys("asdfghjkl:'"), keys("zxcvbnm,.?!"),
    [{ command: "cancel" }, { command: "shift" }, { command: "symbols", label: "#+=" }, { command: "space", label: "Space", span: 8 }],
  ],
  symbols: [
    keys("!@#$%^&*()_"), keys("~`|\\{}[]<>="), keys("+;\"€£¥¢°§×÷"), keys("…«»¿¡•¶©®™¬"),
    [{ command: "cancel" }, { command: "shift" }, { command: "symbols", label: "abc" }, { command: "space", label: "Space", span: 8 }],
  ],
};
const SIDE: readonly KeyDefinition[] = [{ command: "backspace" }, { command: "submit", label: "OK" }];
const CONTROLS: Partial<Record<ActionName, KeyCommand>> = { back: "backspace", details: "shift", option: "space", previous: "left", next: "right", confirm: "submit" };
const BADGES: Partial<Record<KeyCommand, ButtonName>> = { backspace: "b", space: "y", submit: "plus" };
const CONTROLLER_HINTS: readonly ActionHint[] = [
  { action: "back", label: "Delete" }, { action: "option", label: "Space" }, { action: "previous", label: "Move Cursor" }, { action: "confirm", label: "OK" },
];
const KEYBOARD_HINTS: readonly ActionHint[] = [{ action: "confirm", label: "OK", keyboard: "enter" }, { action: "back", label: "Cancel", keyboard: "escape" }];

/** The Switch software keyboard: the entry above, the key grid with its Backspace and OK column below, filling the screen for a game's text request. */
export function SoftwareKeyboard(props: { request: TextInputRequest; onFinish(result: EntryResult, text: string): void }) {
  const entry = new TextEntry();
  const navigation = useNavigation();
  const controller = () => navigation.origin() === "controller";
  const hints = () => controller() ? CONTROLLER_HINTS : KEYBOARD_HINTS;
  const ink = useTone(() => "text"), onAction = useTone(() => "onAction"), surface = useTone(() => "surface");
  const snapshot = () => ({ text: entry.text, caret: entry.caret, shift: entry.shift, symbols: entry.symbols });
  const [state, setState] = createSignal(snapshot());
  entry.addEventListener("change", () => setState(snapshot()));
  createEffect(() => entry.reset(props.request.initialText ?? "", props.request.maxLength ?? null));
  const finish = (result: EntryResult) => props.onFinish(result, entry.text);
  const press = (key: KeyDefinition) => { const result = entry.press(key); if (result) finish(result); };
  onMount(() => onCleanup(entry.listen(window, finish)));
  let root!: HTMLDivElement;
  useInputScope(() => ({ root, overlay: true, navigation: true, hints,
    initialFocus: () => root.querySelector<HTMLElement>(".hz-osk-key:not([data-command])"),
    handle: action => {
      if (action.origin === "keyboard") return action.type !== "move";
      const command = action.type === "back" && !entry.text ? "cancel" : CONTROLS[action.type];
      if (command) press({ command });
      return !!command;
    } }));
  const label = (key: KeyDefinition) => { state(); return entry.label(key); };
  const Key = (props: { key: KeyDefinition }) => {
    const command = "command" in props.key ? props.key.command : undefined;
    const badge = () => controller() && command ? BADGES[command] : undefined;
    const symbol = command && !(props.key as { label?: string }).label ? KEY_SYMBOLS[command] : undefined;
    const stroke = () => command === "submit" ? onAction() : command === "backspace" ? surface() : ink();
    return <button type="button" class="hz-osk-key" style={{ "flex-grow": props.key.span }} data-command={command} data-select-ring aria-label={symbol ? command : undefined}
      data-locked={command === "shift" && state().shift === "locked" || undefined} data-active={command === "shift" && state().shift === "once" || undefined}
      onClick={() => press(props.key)}>
      <Show when={symbol} fallback={<span>{label(props.key)}</span>}>{path => <svg width="28" height="28" viewBox="0 0 24 24" fill="none" stroke={stroke()} stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={path()} /></svg>}</Show>
      <Show when={badge()}>{button => <span class="hz-osk-badge"><ButtonGlyph button={button()} /></span>}</Show>
    </button>;
  };
  return <OverlayPortal><div ref={root} class="hz-osk" role="dialog" aria-label={props.request.title || "Keyboard"}>
    <section class="hz-osk-entry">
      <Show when={props.request.title}><p class="hz-osk-title">{props.request.title}</p></Show>
      <div class="hz-osk-line" data-error={props.request.error ? "" : undefined}>
        <div class="hz-osk-field">
          <Show when={state().text} fallback={<><span class="hz-osk-caret" /><span class="hz-osk-guide">{props.request.text}</span></>}>
            <span>{state().text.slice(0, state().caret)}</span><span class="hz-osk-caret" /><span>{state().text.slice(state().caret)}</span>
          </Show>
        </div>
        <Show when={props.request.maxLength}>{max => <span class="hz-osk-count">{state().text.length}/{max()}</span>}</Show>
      </div>
      <Show when={props.request.error}>{error => <p class="hz-osk-error">{error()}</p>}</Show>
    </section>
    <section class="hz-osk-board">
      <div class="hz-osk-keys">
        <div class="hz-osk-grid">
          <Index each={state().symbols ? LAYOUT.symbols : LAYOUT.letters}>{row => <div class="hz-osk-row"><Index each={row()}>{key => <Key key={key()} />}</Index></div>}</Index>
        </div>
        <div class="hz-osk-side"><Index each={SIDE}>{key => <Key key={key()} />}</Index></div>
      </div>
      <ActionHints hints={hints()} />
    </section>
  </div></OverlayPortal>;
}
