import { For, Show } from "solid-js";
import { Portal } from "solid-js/web";
import { useTextEntry, useTextInputQueue } from "@polymer-fe/solid/text-input";
import type { TextInputRequest } from "@polymer-fe/frontend";
import type { EntryResult, TextInputSource } from "@polymer-fe/frontend/text-input";
import { useShell } from "../../app/shell";
import { ActionButton, Dialog } from "../../ui/controls";
import { Keyboard, TextWell } from "../../ui/keyboard";

/** The keyboard with the text being entered above it. */
function KeyboardPrompt(props: { request: TextInputRequest; onFinish(result: EntryResult, text: string): void }) {
  const typing = useTextEntry(() => props.request, (result, text) => props.onFinish(result, text));
  return <Portal><div class="ob-ime" role="dialog" aria-label={props.request.title || "Keyboard"}>
    <div class="ob-ime-text">
      <Show when={props.request.title}><h2>{props.request.title}</h2></Show>
      <TextWell typing={typing} placeholder={props.request.text} />
      <div class="ob-ime-notes"><span data-error="">{props.request.error}</span><Show when={props.request.maxLength}>{max => <span>{typing.state().text.length}/{max()}</span>}</Show></div>
    </div>
    <Keyboard typing={typing} />
  </div></Portal>;
}

/** Answers the text and message requests `source` raises: a running game, or a text field a controller activated. */
export function TextInputPrompt(props: { source: TextInputSource | null }) {
  const shell = useShell();
  const { queue, request } = useTextInputQueue(() => props.source);
  const resume = () => !shell.state.menu;
  return <Show when={request()}>{current =>
    <Show when={current().kind === "keyboard"} fallback={
      <Dialog open title={current().title || "Message"} onClose={() => queue.answer({ button: null }, resume())}
        buttons={<For each={current().buttons}>{(button, index) =>
          <ActionButton tone={button.role === "accept" || button.role === "yes" ? "green" : "gray"} label={button.label} focusable data-autofocus={index() === 0}
            onClick={() => queue.answer({ button: index() }, resume())} />}</For>}>
        <p>{current().text}</p>
      </Dialog>}>
      <KeyboardPrompt request={current()} onFinish={(result, text) => queue.finish(result, text, resume())} />
    </Show>}
  </Show>;
}
