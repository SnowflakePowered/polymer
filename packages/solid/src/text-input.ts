import { createEffect, createSignal, onCleanup, onMount } from "solid-js";
import { TextEntry, TextInputQueue, type EntryResult, type KeyDefinition, type TextInputSource } from "@polymer-fe/frontend/text-input";
import type { TextInputRequest } from "@polymer-fe/frontend";

export function useTextEntry(request: () => TextInputRequest, finished: (result: EntryResult, text: string) => void) {
  const entry = new TextEntry();
  const snapshot = () => ({ text: entry.text, caret: entry.caret, shift: entry.shift, symbols: entry.symbols });
  const [state, setState] = createSignal(snapshot());
  entry.addEventListener("change", () => setState(snapshot()));
  createEffect(() => entry.reset(request().initialText ?? "", request().maxLength ?? null));
  const finish = (result: EntryResult) => finished(result, entry.text);
  const press = (key: KeyDefinition) => { const result = entry.press(key); if (result) finish(result); };
  onMount(() => onCleanup(entry.listen(window, finish)));
  return { entry, state, finish, press };
}

export function useTextInputQueue(source: () => TextInputSource | null) {
  const queue = new TextInputQueue();
  const [request, setRequest] = createSignal(queue.current);
  queue.addEventListener("change", () => setRequest(queue.current));
  createEffect(() => onCleanup(queue.watch(source())));
  return { queue, request };
}
