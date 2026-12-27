import { createEffect, createMemo, onSettled, createSignal } from "solid-js";
import { TextEntry, TextInputQueue, type EntryResult, type KeyDefinition, type TextInputSource } from "@polymer-fe/frontend/text-input";
import { systemKeyboard as getSystemKeyboard } from "@polymer-fe/frontend/platform";
import type { TextInputRequest } from "@polymer-fe/frontend";

/**
 * Holds a keyboard's text. With a system keyboard, a theme shows a text field bound with `field` in place
 * of its keys: the system keyboard types into the field, and the field and the entry follow each other.
 */
export function useTextEntry(
  request: () => TextInputRequest,
  finished: (result: EntryResult, text: string) => void,
  target?: () => EventTarget | null | undefined,
) {
  const systemKeyboard = createMemo(() => getSystemKeyboard().catch(() => false), { loadingValue: false });
  const entry = new TextEntry();
  const snapshot = () => ({ text: entry.text, caret: entry.caret, shift: entry.shift, symbols: entry.symbols });
  const [state, setState] = createSignal(snapshot());
  entry.addEventListener("change", () => setState(snapshot()));
  createEffect(() => [request().initialText ?? "", request().maxLength ?? null] as const, ([text, limit]) => entry.reset(text, limit));
  const finish = (result: EntryResult) => finished(result, entry.text);
  const press = (key: KeyDefinition) => { const result = entry.press(key); if (result) finish(result); };
  onSettled(() => entry.listen(target?.() ?? window, finish));
  const field = (input: HTMLInputElement) => {
    input.setAttribute("data-system-keyboard", "");
    input.value = entry.text;
    input.addEventListener("input", () => entry.reset(input.value, request().maxLength ?? null));
    entry.addEventListener("change", () => { if (input.value !== entry.text) input.value = entry.text; });
    onSettled(() => input.focus());
  };
  return { entry, state, finish, press, systemKeyboard, field };
}

export function useTextInputQueue(source: () => TextInputSource | null) {
  const queue = new TextInputQueue();
  const [request, setRequest] = createSignal(queue.current);
  queue.addEventListener("change", () => setRequest(queue.current));
  createEffect(source, current => queue.watch(current));
  return { queue, request };
}
