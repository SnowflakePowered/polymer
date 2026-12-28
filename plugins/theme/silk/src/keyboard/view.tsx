import { KEY_SYMBOLS, type KeyDefinition, type KeyRows, type TextEntry } from "@polymer-fe/frontend/text-input";
import { createEffect, createSignal, flush, For, Show } from "solid-js";
import { render } from "@solidjs/web";
import { Glyph, Hint } from "../glyph";
import type { KeyLayout } from "./layout";

type Actions = {
  press(row: number, column: number): void;
  accents(row: number, column: number): void;
  variant(index: number): void;
  cancel(): void;
  submit(): void;
  paste(): void;
};

const hints: Record<string, string> = { shift: "L1", backspace: "B", symbols: "L2", space: "Y", submit: "▶" };
const icons = {
  ...KEY_SYMBOLS,
  submit: "M4 12l5 5L20 6",
  caps: "M12 3l7.5 7.5H16V16H8v-5.5H4.5z M8 20h8",
  paste: "M8 5H5v16h14V5h-3M9 3h6v4H9zM9 12h6M9 16h4",
};

function KeyIcon(props: { name: keyof typeof icons }) {
  return <svg viewBox="0 0 24 24"><path d={icons[props.name]} stroke="currentColor" stroke-width="2"
    stroke-linecap="round" stroke-linejoin="round" fill="none" /></svg>;
}

function KeyLabel(props: { key: KeyDefinition; label: string; page: number; locked: boolean }) {
  const key = props.key;
  if ("char" in key) return <>{props.label}</>;
  const command = key.command;
  return <>
    {command !== "space" && <div class="fk-hint">{hints[command]}</div>}
    {command === "shift" && props.page ? <div class="fk-label">{props.page === 1 ? "½" : "⅔"}</div>
      : command === "shift" && props.locked ? <KeyIcon name="caps" />
      : icons[command] ? <KeyIcon name={command} />
      : command === "space" ? <div class="fk-hint">Y</div>
      : <div class="fk-label">{key.label}</div>}
  </>;
}

export class KeyboardView {
  readonly panel = document.createElement("div");
  private hold = 0;
  private held = false;
  private unmount: () => void;
  private field = createSignal({ text: "", caret: 0 });
  private keysState = createSignal({ page: 0, shift: "off", rows: [] as KeyRows });
  private cursor = createSignal({ row: 0, column: 0, variants: [] as string[], index: 0, accents: false });
  private paste = createSignal<((text: string) => void)>();

  constructor(title: string, private entry: TextEntry, private layout: KeyLayout, system: boolean, private actions: Actions, search = false, inline = false) {
    this.panel.className = "flutterkey";
    this.panel.toggleAttribute("data-system", system);
    this.panel.toggleAttribute("data-search", search);
    this.panel.toggleAttribute("data-inline", inline);
    const [field] = this.field, [keys] = this.keysState, [cursor] = this.cursor, [paste, setPaste] = this.paste;
    const current = (row: number, col: number) => !cursor().variants.length && cursor().row === row && cursor().column === col;
    const cancelHold = () => clearTimeout(this.hold);
    this.update();
    this.keys();
    this.unmount = render(() => {
      let caret: HTMLSpanElement | undefined;
      createEffect(field, () => caret?.scrollIntoView({ block: "nearest" }));
      return <>
        <div class="fk-editor">
          <div class="fk-header">
            <div class="fk-button" role="button" aria-label="Cancel" onClick={actions.cancel}><Hint name="X" /><Glyph name="back" /></div>
            <div class="fk-title">{title}</div>
            <div class="fk-button fk-submit" role="button" aria-label="Confirm" onClick={actions.submit}><Hint name="▶" /><Glyph name="check" /></div>
          </div>
          <div class="fk-field">
            {inline && !field().text && !paste() && <div class="fk-placeholder">{title}...</div>}
            {system ? <input class="fk-system" data-system-keyboard="" aria-label={title || "Text"}
              placeholder={search ? "Search" : undefined} value={field().text} maxlength={entry.maxLength ?? undefined} onInput={event => entry.reset(event.currentTarget.value, entry.maxLength)} />
              : <Show when={paste()} fallback={
                <div class="fk-text">{field().text.slice(0, field().caret)}<span class="fk-caret" ref={el => caret = el} />{search && !field().text ? "Search" : field().text.slice(field().caret)}</div>
              }>{insert =>
                <input class="fk-paste" placeholder="Paste with Ctrl+V" onInput={event => {
                  const value = event.currentTarget.value;
                  const save = insert();
                  event.currentTarget.blur();
                  save(value);
                }} onBlur={() => setPaste(undefined)} />
              }</Show>}
          </div>
        </div>
        {!system && <div class="fk-body">
          <div class="fk-tools">
            <Show when={cursor().variants.length} fallback={<>
              <div class="fk-chip" data-current={cursor().row < 0 ? "" : undefined} onClick={actions.paste}><KeyIcon name="paste" />Paste</div>
              <div class="fk-chip" data-muted={cursor().accents ? undefined : ""} onClick={() => actions.accents(layout.row, layout.column)}>
                <div class="fk-hint">R1</div>Accents
              </div>
            </>}>
              <For each={cursor().variants}>{(letter, i) => <div class="fk-chip fk-variant"
                data-current={cursor().index === i() ? "" : undefined} onClick={() => actions.variant(i())}>{letter}</div>}</For>
            </Show>
          </div>
          <div class="fk-grid">
            <For each={keys().rows}>{(line, row) =>
              <div class="fk-row">
                <For each={line}>{(key, column) => {
                  const command = "command" in key ? key.command : undefined;
                  return <div class="fk-key" style={{ "grid-column": "span " + (key.span ?? 1) }}
                    aria-label={command} data-key={command} data-current={current(row(), column()) ? "" : undefined}
                    data-shift={command === "shift" && keys().shift !== "off" ? "" : undefined}
                    onPointerUp={cancelHold} onPointerLeave={cancelHold} onPointerCancel={cancelHold}
                    onPointerDown={() => this.holdKey(key, row(), column())}
                    onClick={() => { if (!this.held) actions.press(row(), column()); this.held = false; }}>
                    <Show when={!command && layout.variants(key, keys().shift !== "off")[0]}>{letter =>
                      <span class="fk-alternate">{letter()}</span>
                    }</Show>
                    <KeyLabel key={key} page={keys().page} locked={keys().shift === "locked"}
                      label={"char" in key ? keys().shift === "off" ? key.char : entry.label(key) : ""} />
                  </div>;
                }}</For>
              </div>
            }</For>
          </div>
        </div>}
      </>;
    }, this.panel);
  }

  private holdKey(key: KeyDefinition, row: number, column: number) {
    clearTimeout(this.hold);
    this.held = false;
    if (this.layout.variants(key, false).length) this.hold = setTimeout(() => {
      this.held = true;
      this.actions.accents(row, column);
    }, 450);
  }

  update() {
    const { text, caret } = this.entry;
    this.field[1]({ text, caret });
  }

  requestPaste(insert: (text: string) => void) {
    if (this.paste[0]()) return;
    flush(() => this.paste[1](() => insert));
    this.panel.querySelector("input")?.focus();
  }

  keys() {
    this.keysState[1]({ page: this.layout.page, shift: this.entry.shift, rows: this.layout.rows });
    this.focus();
  }

  focus(variants: string[] = [], index = 0) {
    const { row, column, current } = this.layout;
    this.cursor[1]({ row, column, variants, index, accents: !!this.layout.variants(current, false).length });
  }

  dispose() {
    clearTimeout(this.hold);
    this.unmount();
  }
}
