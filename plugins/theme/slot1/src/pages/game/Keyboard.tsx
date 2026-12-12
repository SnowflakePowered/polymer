import { For, Index, Show, createEffect, createSignal, onCleanup, onMount } from "solid-js";
import type { TextInputRequest } from "@polymer-fe/frontend";
import type { TextInputSource } from "@polymer-fe/frontend/text-input";
import { TextEntry, TextInputQueue, type EntryResult, type KeyCommand, type KeyDefinition } from "@polymer-fe/frontend/text-input";
import { useShell } from "../../app/shell";
import { ActionButton, Dialog, Glyph } from "../../ui/controls";
import { useInputScope, useNavigation, type ActionName } from "@polymer-fe/solid/navigation";

const keys = (row: string): KeyDefinition[] => [...row].map(char => ({ char }));
const LETTERS = ["1234567890", "qwertyuiop", "asdfghjkl'", "zxcvbnm,.-"].map(keys);
const SYMBOLS = ["1234567890", "!@#$%&*()?", "_+=/\\:;\"~|", "[]{}<>^`,."].map(keys);
const BOTTOM: readonly { command: KeyCommand; span: number }[] = [
  { command: "shift", span: 1.5 }, { command: "symbols", span: 1.5 }, { command: "space", span: 4 }, { command: "backspace", span: 1.5 }, { command: "submit", span: 1.5 },
];
const CONTROLS: Partial<Record<ActionName, KeyCommand>> = { back: "backspace", option: "space", details: "shift", previous: "left", next: "right", confirm: "submit" };
const PAD_HINTS: readonly [ActionName, string][] = [["back", "Delete"], ["option", "Space"], ["details", "Shift"], ["previous", ""], ["next", "Move"], ["confirm", "Done"]];
const KEY_HINTS: readonly [ActionName, string][] = [["activate", "Done"], ["back", "Cancel"]];
const SHIFT_LABELS = { off: "Shift", once: "SHIFT", locked: "CAPS" };

/** Socket's on-screen keyboard: a preview line with hints, four rows of ten keys and a Shift, symbols, Space, Delete and Done row. */
function Keyboard(props: { request: TextInputRequest; onFinish(result: EntryResult, text: string): void }) {
  const entry = new TextEntry();
  const navigation = useNavigation();
  const snapshot = () => ({ text: entry.text, caret: entry.caret, shift: entry.shift, symbols: entry.symbols });
  const [state, setState] = createSignal(snapshot());
  entry.addEventListener("change", () => setState(snapshot()));
  createEffect(() => entry.reset(props.request.initialText ?? "", props.request.maxLength ?? null));
  const finish = (result: EntryResult) => props.onFinish(result, entry.text);
  const press = (key: KeyDefinition) => { const result = entry.press(key); if (result) finish(result); };
  onMount(() => onCleanup(entry.listen(window, finish)));
  let root!: HTMLDivElement;
  useInputScope(() => ({ root, overlay: true, navigation: true,
    initialFocus: () => root.querySelectorAll<HTMLElement>(".sk-key")[10],
    handle: action => {
      if (action.origin === "keyboard") return action.type !== "move";
      const command = action.type === "back" && !entry.text ? "cancel" : CONTROLS[action.type];
      if (command) press({ command });
      return !!command;
    } }));
  const bottomLabel = (command: KeyCommand) => command === "shift" ? SHIFT_LABELS[state().shift]
    : command === "symbols" ? state().symbols ? "abc" : "#+=" : { space: "Space", backspace: "Delete", submit: "Done" }[command as string];
  const charLabel = (key: KeyDefinition) => { state(); return entry.label(key); };
  return <div class="sk-osk-scrim"><div ref={root} class="sk-osk" role="dialog" aria-label={props.request.title || "Keyboard"}>
    <div class="sk-osk-top">
      <div class="sk-osk-preview">
        <Show when={props.request.title}><small>{props.request.title}</small></Show>
        <p data-error={props.request.error ? "" : undefined}>
          <Show when={state().text} fallback={<><span class="sk-osk-caret">|</span><span class="sk-osk-placeholder">{props.request.text}</span></>}>
            <span>{state().text.slice(0, state().caret)}</span><span class="sk-osk-caret">|</span><span>{state().text.slice(state().caret)}</span>
          </Show>
        </p>
        <Show when={props.request.error}>{error => <small class="sk-osk-error">{error()}</small>}</Show>
      </div>
      <Show when={props.request.maxLength}>{max => <span class="sk-osk-count">{state().text.length}/{max()}</span>}</Show>
      <div class="sk-osk-hints"><For each={navigation.origin() === "controller" ? PAD_HINTS : KEY_HINTS}>{([action, label]) =>
        <span class="sk-osk-hint"><Glyph action={action} />{label}</span>}</For></div>
    </div>
    <Index each={state().symbols ? SYMBOLS : LETTERS}>{row =>
      <div class="sk-osk-row"><Index each={row()}>{key =>
        <button type="button" class="sk-key" onClick={() => press(key())}>{charLabel(key())}</button>}</Index></div>}</Index>
    <div class="sk-osk-row"><For each={BOTTOM}>{key =>
      <button type="button" class="sk-key" data-command={key.command} style={{ "flex-grow": key.span }}
        data-active={key.command === "shift" && state().shift !== "off" || key.command === "symbols" && state().symbols || undefined}
        onClick={() => press({ command: key.command })}>{bottomLabel(key.command)}</button>}</For></div>
  </div></div>;
}

/** Answers the text and message requests `source` raises: a running game, or a text field a controller activated. */
export function TextInputPrompt(props: { source: TextInputSource | null }) {
  const shell = useShell();
  const queue = new TextInputQueue();
  const [request, setRequest] = createSignal(queue.current);
  queue.addEventListener("change", () => setRequest(queue.current));
  createEffect(() => onCleanup(queue.watch(props.source)));
  const resume = () => !shell.state.menu;
  return <Show when={request()}>{current =>
    <Show when={current().kind === "keyboard"} fallback={
      <Dialog open title={current().title || "Message"} onClose={() => queue.answer({ button: null }, resume())}
        buttons={<For each={current().buttons}>{(button, index) =>
          <ActionButton tone={button.role === "accept" || button.role === "yes" ? "green" : "gray"} label={button.label} focusable data-autofocus={index() === 0}
            onClick={() => queue.answer({ button: index() }, resume())} />}</For>}>
        <p>{current().text}</p>
      </Dialog>}>
      <Keyboard request={current()} onFinish={(result, text) => queue.finish(result, text, resume())} />
    </Show>}
  </Show>;
}
