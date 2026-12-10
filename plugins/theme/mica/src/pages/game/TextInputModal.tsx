import { For, Show, createEffect, createSignal, onCleanup } from "solid-js";
import { TextInputQueue, type TextInputSource } from "@polymer-fe/frontend/text-input";
import { useShell } from "../../app/shell";
import { Button, Modal } from "../../ui";
import { TouchKeyboard } from "./TouchKeyboard";

export function TextInputModal(props: { source?: TextInputSource }) {
  const shell = useShell();
  const queue = new TextInputQueue();
  const [request, setRequest] = createSignal(queue.current);
  queue.addEventListener("change", () => setRequest(queue.current));
  createEffect(() => onCleanup(queue.watch(props.source ?? shell.state.launch)));
  const resume = () => !shell.state.menu;
  return <Show when={request()}>{current =>
    <Show when={current().kind === "keyboard"} fallback={
      <Modal open class="mc-text-input-modal" onClose={() => queue.answer({ button: null }, resume())}
        title={current().title || "Message"} description={current().text}
        initialFocus={() => document.querySelector<HTMLElement>(".mc-text-input-modal button")}
        buttons={<For each={current().buttons}>{(button, index) =>
          <Button primary={button.role === "accept" || button.role === "yes"} onClick={() => queue.answer({ button: index() }, resume())}>{button.label}</Button>}</For>} />}>
      <TouchKeyboard request={current()} onFinish={(result, text) => queue.finish(result, text, resume())} />
    </Show>}
  </Show>;
}
