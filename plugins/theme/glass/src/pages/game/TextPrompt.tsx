import { For, Index, Show, createEffect, createSignal, onCleanup, onMount, useContext } from "solid-js";
import { Portal } from "solid-js/web";
import type { TextInputRequest } from "@polymer-fe/frontend";
import { KEY_SYMBOLS, TextEntry, TextInputQueue, type TextInputSource, type EntryResult, type KeyCommand, type KeyDefinition, type KeyboardLayout } from "@polymer-fe/frontend/text-input";
import { useShell } from "../../app/shell";
import { useInputScope, type ActionName } from "../../ui/input";
import { Button, Glass, INK, OverlayMount, Sheet } from "../../ui/controls";

const keys = (chars: string): KeyDefinition[] => [...chars].map(char => ({ char }));
const BACKSPACE: KeyDefinition = { command: "backspace", span: 1.6 };
const LAYOUT: KeyboardLayout = {
  letters: [
    [...keys("qwertyuiop"), BACKSPACE],
    [...keys("asdfghjkl"), { char: "'", shifted: "\"" }, { command: "submit", span: 1.6 }],
    [{ command: "shift", span: 1.6 }, ...keys("zxcvbnm"), { char: ",", shifted: ";" }, { char: ".", shifted: ":" }, { command: "shift" }],
    [{ command: "symbols", label: "123", span: 1.6 }, { command: "space", span: 7 }, { command: "left" }, { command: "right" }, { command: "cancel", label: "Esc", span: 1.4 }],
  ],
  symbols: [
    [...keys("1234567890"), BACKSPACE],
    [...keys("@#$&*()-+"), { char: "/" }, { command: "submit", span: 1.6 }],
    [{ char: "~", span: 1.6 }, ...keys("%=;:!?^_"), { char: "\\" }],
    [{ command: "symbols", label: "ABC", span: 1.6 }, { command: "space", span: 7 }, { command: "left" }, { command: "right" }, { command: "cancel", label: "Esc", span: 1.4 }],
  ],
};
const CONTROLS: Partial<Record<ActionName, KeyCommand>> = { back: "cancel", details: "backspace", option: "space", previous: "left", next: "right", confirm: "submit" };

function Keyboard(props: { request: TextInputRequest; onFinish(result: EntryResult, text: string): void }) {
  const entry = new TextEntry();
  const snapshot = () => ({ text: entry.text, caret: entry.caret, shift: entry.shift, symbols: entry.symbols });
  const [state, setState] = createSignal(snapshot());
  entry.addEventListener("change", () => setState(snapshot()));
  createEffect(() => entry.reset(props.request.initialText ?? "", props.request.maxLength ?? null));
  const finish = (result: EntryResult) => props.onFinish(result, entry.text);
  const press = (key: KeyDefinition) => { const result = entry.press(key); if (result) finish(result); };
  onMount(() => onCleanup(entry.listen(window, finish)));
  let root!: HTMLDivElement;
  useInputScope(() => ({ root, overlay: true, navigation: true,
    initialFocus: () => root.querySelector<HTMLElement>(".gl-key:not([data-command])"),
    handle: action => {
      if (action.origin === "keyboard") return action.type !== "move";
      const command = CONTROLS[action.type];
      if (command) press({ command });
      return !!command;
    } }));
  const label = (key: KeyDefinition) => { state(); return entry.label(key); };
  return <Portal mount={useContext(OverlayMount)}><div class="gl-scrim gl-osk-layer"><div ref={root} class="gl-osk gl-surface" role="dialog" aria-label={props.request.title || "Keyboard"}>
    <Glass bend={0.12} dispersion={0.08} tint={0.5} rim={0.8} />
    <span class="gl-osk-title">{props.request.title || props.request.text || "Enter Text"}</span>
    <div class="gl-osk-field" data-error={props.request.error ? "" : undefined}>
      <span>{state().text.slice(0, state().caret)}</span><span class="gl-osk-caret" /><span>{state().text.slice(state().caret)}</span>
      <Show when={props.request.maxLength}>{max => <small>{state().text.length}/{max()}</small>}</Show>
    </div>
    <Show when={props.request.error}>{error => <p class="gl-osk-error">{error()}</p>}</Show>
    <Index each={state().symbols ? LAYOUT.symbols : LAYOUT.letters}>{row => <div class="gl-osk-row">
      <Index each={row()}>{key => {
        const command = () => { const current = key(); return "command" in current ? current.command : undefined; };
        const symbol = () => command() && !(key() as { label?: string }).label ? KEY_SYMBOLS[command()!] : undefined;
        const active = () => command() === "shift" && state().shift !== "off";
        return <button type="button" class="gl-key" style={{ "flex-grow": key().span ?? 1 }} data-command={command()} data-active={active() || undefined} aria-label={symbol() ? command() : undefined} onClick={() => press(key())}>
          <Show when={symbol()} fallback={label(key())}>{path => <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke={active() ? "#ffffff" : INK} stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={path()} /></svg>}</Show>
        </button>;
      }}</Index>
    </div>}</Index>
  </div></div></Portal>;
}

export function TextPrompt(props: { source?: TextInputSource }) {
  const shell = useShell();
  const queue = new TextInputQueue();
  const [request, setRequest] = createSignal(queue.current);
  queue.addEventListener("change", () => setRequest(queue.current));
  createEffect(() => onCleanup(queue.watch(props.source ?? shell.state.launch)));
  const resume = () => !shell.state.menu;
  return <Show when={request()}>{current =>
    <Show when={current().kind === "keyboard"} fallback={
      <Sheet open title={current().title || "Message"} onClose={() => queue.answer({ button: null }, resume())}
        buttons={<><div class="gl-spacer" /><For each={current().buttons}>{(button, index) =>
          <Button tone={button.role === "accept" || button.role === "yes" ? "prominent" : "plain"} label={button.label} data-autofocus={index() === 0} onClick={() => queue.answer({ button: index() }, resume())} />}</For></>}>
        <p class="gl-note">{current().text}</p>
      </Sheet>}>
      <Keyboard request={current()} onFinish={(result, text) => queue.finish(result, text, resume())} />
    </Show>}
  </Show>;
}
