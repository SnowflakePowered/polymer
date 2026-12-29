import { For, Show } from "solid-js";
import { Motion } from "solid-motion";
import { Portal } from "@solidjs/web";
import { useInputScope } from "@polymer-fe/solid/navigation";
import { useTextEntry, useTextInputQueue } from "@polymer-fe/solid/text-input";
import type { TextInputRequest } from "@polymer-fe/frontend";
import type { EntryResult, TextInputSource } from "@polymer-fe/frontend/text-input";
import { useShell } from "../../app/shell";
import { ActionButton, Dialog } from "../../ui/controls";
import { Keyboard, TextWell } from "../../ui/keyboard";

/** A field the system keyboard types into, standing in for the keyboard's keys. */
function SystemField(props: { typing: ReturnType<typeof useTextEntry>; label: string; placeholder: string }) {
  let root!: HTMLInputElement;
  useInputScope(() => ({ root, overlay: true, handle: action => {
    if (action.origin === "keyboard") return false;
    if (action.type === "back") props.typing.finish("cancel");
    else if (action.type === "confirm") props.typing.finish("submit");
    else return false;
    return true;
  } }));
  return <input ref={element => { root = element; props.typing.field(element); }} class="ob-well ob-well-text" aria-label={props.label} placeholder={props.placeholder} />;
}

/** The keyboard with the text being entered above it, or a field for the system keyboard where there is one. */
export function KeyboardPrompt(props: { request: TextInputRequest; onFinish(result: EntryResult, text: string): void }) {
  const typing = useTextEntry(() => props.request, (result, text) => props.onFinish(result, text));
  return <Portal><Motion.div initial={{ opacity: 0 }} animate={{ opacity: 1 }} transition={{ duration: 0.2, ease: "easeOut" }} class="ob-ime" role="dialog" aria-label={props.request.title || "Keyboard"}>
    <div class="ob-ime-text">
      <Show when={props.request.title}><h2>{props.request.title}</h2></Show>
      <Show when={!typing.systemKeyboard()} fallback={<SystemField typing={typing} label={props.request.title || "Text"} placeholder={props.request.text} />}>
        <TextWell typing={typing} placeholder={props.request.text} />
      </Show>
      <div class="ob-ime-notes"><span data-error="">{props.request.error}</span><Show when={props.request.maxLength}>{max => <span>{typing.state().text.length}/{max()}</span>}</Show></div>
    </div>
    <Show when={!typing.systemKeyboard()}><Keyboard typing={typing} /></Show>
  </Motion.div></Portal>;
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
