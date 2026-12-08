import { For, Show, createEffect, createSignal, onCleanup } from "solid-js";
import type { LaunchInstance } from "@polymer-fe/frontend";
import { TextInputQueue } from "@polymer-fe/frontend/text-input";
import { Button, Dialog } from "../../ui";
import { useShell } from "../../app/shell-context";
import { SoftwareKeyboard } from "./SoftwareKeyboard";

export function TextInputPrompt(props: { launch: LaunchInstance }) {
  const shell = useShell();
  const queue = new TextInputQueue();
  const [request, setRequest] = createSignal(queue.current);
  queue.addEventListener("change", () => setRequest(queue.current));
  createEffect(() => onCleanup(queue.watch(props.launch)));
  const resume = () => !shell.model.pauseOpen && !shell.model.gamepadOpen;
  return <Show when={request()}>{current =>
    <Show when={current().kind === "keyboard"} fallback={
      <Dialog open title={current().title || "Message"} description={current().text}
        onOpenChange={open => { if (!open) queue.answer({ button: null }, resume()); }}
        actions={<For each={current().buttons}>{(button, index) =>
          <Button appearance={button.role === "accept" || button.role === "yes" ? "primary" : "secondary"} onClick={() => queue.answer({ button: index() }, resume())}>{button.label}</Button>}</For>}>
        <Show when={current().error}>{error => <p class="hz-description">{error()}</p>}</Show>
      </Dialog>}>
      <SoftwareKeyboard request={current()} onFinish={(result, text) => queue.finish(result, text, resume())} />
    </Show>}
  </Show>;
}
