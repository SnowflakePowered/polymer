import { For, Show, useContext } from "solid-js";
import { useTextEntry, useTextInputQueue } from "@polymer-fe/solid/text-input";
import { Portal } from "@solidjs/web";
import type { TextInputRequest } from "@polymer-fe/frontend";
import { KEY_SYMBOLS, type TextInputSource, type EntryResult, type KeyCommand, type KeyDefinition, type KeyboardLayout } from "@polymer-fe/frontend/text-input";
import { useShell } from "../../app/shell";
import { useInputScope, type ActionName } from "../../ui/input";
import { Button, ControlGlass, Glass, INK, OverlayMount, Sheet, controlGlass } from "../../ui/controls";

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
  const { entry, state, finish, press, systemKeyboard, field } = useTextEntry(() => props.request, (result, text) => props.onFinish(result, text));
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
    <Glass />
    <span class="gl-osk-title">{props.request.title || props.request.text || "Enter Text"}</span>
    <div class="gl-osk-field" data-error={props.request.error ? "" : undefined}>
      <Show when={!systemKeyboard()} fallback={<input ref={field} class="gl-osk-input" aria-label={props.request.title || "Text"} />}>
        <span>{state().text.slice(0, state().caret)}</span><span class="gl-osk-caret" /><span>{state().text.slice(state().caret)}</span>
      </Show>
      <Show when={props.request.maxLength}>{max => <small>{state().text.length}/{max()}</small>}</Show>
    </div>
    <Show when={props.request.error}>{error => <p class="gl-osk-error">{error()}</p>}</Show>
    <For keyed={false} each={systemKeyboard() ? [] : state().symbols ? LAYOUT.symbols : LAYOUT.letters}>{row => <div class="gl-osk-row">
      <For keyed={false} each={row()}>{key => {
        const command = () => { const current = key(); return "command" in current ? current.command : undefined; };
        const symbol = () => command() && !(key() as { label?: string }).label ? KEY_SYMBOLS[command()!] : undefined;
        const active = () => command() === "shift" && state().shift !== "off";
        return <button type="button" class="gl-key" style={{ "flex-grow": key().span ?? 1 }} data-command={command()} data-active={active() || undefined} aria-label={symbol() ? command() : undefined} data-glass={controlGlass()} onClick={() => press(key())}>
          <ControlGlass />
          <Show when={symbol()} fallback={label(key())}>{path => <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke={active() ? "#ffffff" : INK} stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={path()} /></svg>}</Show>
        </button>;
      }}</For>
    </div>}</For>
  </div></div></Portal>;
}

export function TextPrompt(props: { source?: TextInputSource }) {
  const shell = useShell();
  const { queue, request } = useTextInputQueue(() => props.source ?? shell.state.launch);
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
