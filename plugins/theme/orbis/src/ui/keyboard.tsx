import { For, Match, Show, Switch, createSignal, onSettled } from "solid-js";
import { useInputScope, type ActionName } from "@polymer-fe/solid/navigation";
import type { useTextEntry } from "@polymer-fe/solid/text-input";
import type { KeyCommand, KeyDefinition } from "@polymer-fe/frontend/text-input";

type Page = "letters" | "symbols" | "accents";
type Rows = readonly [string, string, string];
type Key = { row: number; x: number; width: number; press: KeyDefinition | { page: Page } | { arrangement: true }; tone?: "mauve" | "black" | "green"; name?: string };

const ARRANGEMENTS: readonly Rows[] = [["qwertyuiop", "asdfghjkl", "zxcvbnm"], ["qwertzuiop", "asdfghjkl", "yxcvbnm"], ["azertyuiop", "qsdfghjkl", "wxcvbnm"]];
const SYMBOLS: Rows = ["1234567890", "@#$%&-+()", "*\"':;/_"];
const MORE_SYMBOLS: Rows = ["~|\\^<>[]{}", "€£¥§©®°•…", "=¿¡«»·÷"];
const ACCENTS: Rows = ["àáâäãåæçèé", "êëìíîïñòó", "ôöõøùúü"];
const STARTS = [13, 60, 154], STEP = 94, WIDTH = 88;
const CONTROLS: Partial<Record<ActionName, KeyCommand>> = { back: "backspace", option: "space", details: "shift", previous: "left", next: "right", confirm: "submit" };

const characters = (rows: Rows, shifted?: Rows): Key[] => rows.flatMap((line, row) => [...line].map((char, index) => ({ row, x: STARTS[row] + STEP * index, width: WIDTH, press: { char, shifted: shifted?.[row][index] } })));

const FIXED: readonly Key[] = [
  { row: 2, x: 13, width: 134, press: { command: "shift" }, tone: "mauve", name: "Shift" },
  { row: 2, x: 811, width: 136, press: { command: "backspace" }, tone: "mauve", name: "Delete" },
  { row: 3, x: 13, width: 44, press: { command: "cancel" }, tone: "black", name: "Close" },
  { row: 3, x: 76, width: 72, press: { page: "symbols" }, tone: "mauve", name: "Symbols" },
  { row: 3, x: 154, width: 56, press: { arrangement: true }, tone: "mauve", name: "Keyboard layout" },
  { row: 3, x: 217, width: 56, press: { char: ",", shifted: "?" } },
  { row: 3, x: 279, width: 56, press: { command: "left" }, tone: "mauve", name: "Left" },
  { row: 3, x: 342, width: 276, press: { command: "space" }, tone: "mauve", name: "Space" },
  { row: 3, x: 624, width: 56, press: { command: "right" }, tone: "mauve", name: "Right" },
  { row: 3, x: 687, width: 56, press: { char: ".", shifted: "!" } },
  { row: 3, x: 748, width: 56, press: { page: "accents" }, tone: "mauve", name: "Accents" },
  { row: 3, x: 811, width: 136, press: { command: "submit" }, tone: "green", name: "Enter" },
];

const [arrangement, setArrangement] = createSignal(0);

function ShiftFace(props: { shift: "off" | "once" | "locked" }) {
  return <svg viewBox="0 0 40 40" aria-hidden="true">
    <Show when={props.shift === "off"} fallback={<>
      <path d="M20 4 34 19H26V31H14V19H6Z" fill="none" stroke="#ffffff" stroke-width="3" />
      <Show when={props.shift === "locked"}><path d="M13 36H27" stroke="#ffffff" stroke-width="3" /></Show>
    </>}>
      <rect x="2" y="2" width="36" height="36" rx="2" fill="#ffffff" />
      <path d="M20 5 33 19H25V34H15V19H7Z" fill="#a890a8" />
    </Show>
  </svg>;
}

function Face(props: { of: Key; page: Page; shift: "off" | "once" | "locked"; label: string }) {
  const command = () => "command" in props.of.press ? props.of.press.command : undefined;
  return <Switch fallback={props.label}>
    <Match when={command() === "shift"}><ShiftFace shift={props.shift} /></Match>
    <Match when={command() === "backspace"}><svg viewBox="0 0 46 32" aria-hidden="true"><path d="M1 16 14 3H44V29H14Z" fill="#ffffff" /><path d="M22 10 34 22M34 10 22 22" stroke="#a890a8" stroke-width="4" /></svg></Match>
    <Match when={command() === "cancel"}><svg viewBox="0 0 34 34" aria-hidden="true"><path d="M3 4 17 15 31 4M3 17 17 29 31 17" fill="none" stroke="#ffffff" stroke-width="5.5" /></svg></Match>
    <Match when={command() === "left"}><svg viewBox="-8.2 -6.2 38.4 38.4" aria-hidden="true"><path d="M16.35 1.3V22.7L0.8 12Z" fill="#ffffff" /></svg></Match>
    <Match when={command() === "right"}><svg viewBox="-9.2 -6.2 38.4 38.4" aria-hidden="true"><path d="M3.65 1.3V22.7L19.2 12Z" fill="#ffffff" /></svg></Match>
    <Match when={command() === "submit"}><svg viewBox="0 0 56 32" aria-hidden="true"><path d="M2 20 18 9V16H44Q48 16 48 12V3H54V14Q54 24 44 24H18V31Z" fill="#ffffff" /></svg></Match>
    <Match when={command() === "space"}>Space</Match>
    <Match when={"arrangement" in props.of.press}><svg viewBox="0 0 38 28" aria-hidden="true"><rect x="1" y="1" width="36" height="26" rx="2" fill="#ffffff" />
      <path d="M5 6.5H33M5 12.5H33" stroke="#a890a8" stroke-width="4" stroke-dasharray="4 2" /><path d="M5 20H9M12 20H26M29 20H33" stroke="#a890a8" stroke-width="4" /></svg></Match>
    <Match when={"page" in props.of.press}>{"page" in props.of.press && props.page === props.of.press.page ? "abc" : props.of.name === "Symbols" ? "@123" : "á"}</Match>
  </Switch>;
}

/** The Vita's keyboard panel, which types into `typing`. */
export function Keyboard(props: { typing: ReturnType<typeof useTextEntry> }) {
  let root!: HTMLDivElement;
  onSettled(() => {
    const slide = root.animate({ transform: ["translateY(6rem)", "translateY(0rem)"] }, { duration: 200, easing: "ease-out" });
    return () => slide.cancel();
  });
  const [page, setPage] = createSignal<Page>("letters");
  const { entry, state, press } = props.typing;
  const rows = () => ({ letters: () => characters(ARRANGEMENTS[arrangement()]), symbols: () => characters(SYMBOLS, MORE_SYMBOLS), accents: () => characters(ACCENTS) })[page()]();
  const activate = (key: Key["press"]) => {
    if ("page" in key) setPage(current => current === key.page ? "letters" : key.page);
    else if ("arrangement" in key) { setPage("letters"); setArrangement(current => (current + 1) % ARRANGEMENTS.length); }
    else press(key);
  };
  const label = (key: Key) => { state(); return "char" in key.press ? entry.label(key.press) : key.name!; };
  useInputScope(() => ({ root, overlay: true, navigation: true, initialFocus: () => root.querySelector<HTMLElement>(".ob-key"), handle: action => {
    if (action.origin === "keyboard") return action.type !== "move";
    const command = action.type === "back" && !entry.text ? "cancel" : CONTROLS[action.type];
    if (command) press({ command });
    return !!command;
  } }));
  return <div ref={root} class="ob-osk" role="group" aria-label="Keyboard"><div class="ob-osk-keys">
    <For each={[...rows(), ...FIXED]}>{key => <button type="button" class="ob-key" data-tone={key.tone} aria-label={label(key)}
      style={{ left: `${key.x / 16}rem`, top: `${(11 + 58 * key.row) / 16}rem`, width: `${key.width / 16}rem` }} onClick={() => activate(key.press)}><Face of={key} page={page()} shift={state().shift} label={label(key)} /></button>}</For>
  </div></div>;
}

/** The text being typed, with its caret, in the dark well text is entered in. */
export function TextWell(props: { typing: ReturnType<typeof useTextEntry>; placeholder?: string }) {
  const state = props.typing.state;
  return <p class="ob-well"><Show when={state().text} fallback={<><i class="ob-caret" /><span class="ob-well-empty">{props.placeholder}</span></>}>
    <span class="ob-well-text">{state().text.slice(0, state().caret)}</span><i class="ob-caret" /><span class="ob-well-text">{state().text.slice(state().caret)}</span>
  </Show></p>;
}
