import { For, Show, createEffect, createSignal, onCleanup } from "solid-js";
import type { TextInputRequest } from "@polymer-fe/frontend";
import { useShell } from "../../app/shell";
import { Button, Modal, TextField } from "../../ui";

export function TextInputModal() {
  const shell = useShell();
  const [queue, setQueue] = createSignal<readonly TextInputRequest[]>([]);
  const [text, setText] = createSignal("");
  const request = () => queue()[0] ?? null;
  createEffect(() => {
    const launch = shell.state.launch;
    if (!launch) return setQueue([]);
    const received = (event: Event) => {
      const detail = (event as CustomEvent<TextInputRequest>).detail;
      if (!request()) setText(detail.initialText ?? "");
      setQueue(pending => [...pending.filter(entry => entry.id !== detail.id), detail]);
      launch.deactivateInput();
    };
    launch.addEventListener("textinput", received);
    onCleanup(() => launch.removeEventListener("textinput", received));
  });
  const answer = (button: number | null) => {
    const current = request();
    const launch = shell.state.launch;
    if (!current || !launch) return;
    const value = current.kind === "keyboard" ? text() : null;
    const remaining = queue().slice(1);
    setQueue(remaining);
    setText(remaining[0]?.initialText ?? "");
    if (!remaining.length && !shell.state.menu) launch.activateInput();
    launch.answerTextInput(current.id, { button, text: value });
  };
  return <Show when={request()}>{current =>
    <Modal open class="mc-text-input-modal" onClose={() => answer(null)}
      title={current().title || (current().kind === "keyboard" ? "Enter text" : "Message")}
      description={current().kind === "message" ? current().text : current().error ?? undefined}
      initialFocus={() => document.querySelector<HTMLElement>(".mc-text-input-modal input, .mc-text-input-modal button")}
      buttons={<For each={current().buttons}>{(button, index) =>
        <Button primary={button.role === "accept" || button.role === "yes"} onClick={() => answer(index())}>{button.label}</Button>}</For>}>
      <Show when={current().kind === "keyboard"}>
        <TextField label={current().text || "Text"} value={text()} bottomSeparator="none" onChange={setText} />
      </Show>
    </Modal>}
  </Show>;
}
