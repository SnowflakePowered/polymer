import { For, Show, createSignal, onCleanup } from "solid-js";
import type { LaunchInstance, TextInputRequest } from "@polymer-fe/frontend";
import { Button, Dialog, TextField } from "../../ui";
import { useShell } from "../../app/shell-context";

export function TextInputPrompt(props: { launch: LaunchInstance }) {
  const shell = useShell();
  const [queue, setQueue] = createSignal<readonly TextInputRequest[]>([]);
  const [text, setText] = createSignal("");
  const request = () => queue()[0] ?? null;
  const received = (event: Event) => {
    const detail = (event as CustomEvent<TextInputRequest>).detail;
    if (!request()) setText(detail.initialText ?? "");
    setQueue(pending => [...pending.filter(entry => entry.id !== detail.id), detail]);
    props.launch.deactivateInput();
  };
  props.launch.addEventListener("textinput", received);
  onCleanup(() => props.launch.removeEventListener("textinput", received));
  const answer = (button: number | null) => {
    const current = request();
    if (!current) return;
    const value = current.kind === "keyboard" ? text() : null;
    const remaining = queue().slice(1);
    setQueue(remaining);
    setText(remaining[0]?.initialText ?? "");
    if (!remaining.length && !shell.model.pauseOpen && !shell.model.gamepadOpen) props.launch.activateInput();
    props.launch.answerTextInput(current.id, { button, text: value });
  };
  return <Show when={request()}>{current =>
    <Dialog open title={current().title || (current().kind === "keyboard" ? "Enter text" : "Message")}
      description={current().kind === "message" ? current().text : undefined}
      onOpenChange={open => { if (!open) answer(null); }}
      actions={<For each={current().buttons}>{(button, index) =>
        <Button appearance={button.role === "accept" || button.role === "yes" ? "primary" : "secondary"} onClick={() => answer(index())}>{button.label}</Button>}</For>}>
      <Show when={current().kind === "keyboard"}>
        <TextField label={current().text || "Text"} value={text()} error={current().error ?? undefined} onValueChange={setText} />
      </Show>
      <Show when={current().kind === "message" && current().error}>{error => <p class="hz-description">{error()}</p>}</Show>
    </Dialog>}
  </Show>;
}
