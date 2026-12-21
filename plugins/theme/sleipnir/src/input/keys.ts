import { QObject } from "../engine/object";
import type { Item } from "../items/item";
import { FocusManager } from "./focus";

export const KEYS: Readonly<Record<string, number>> = {
  Escape: 0x01000000, Tab: 0x01000001, Backtab: 0x01000002, Backspace: 0x01000003, Return: 0x01000004, Enter: 0x01000005,
  Delete: 0x01000007, Home: 0x01000010, End: 0x01000011, Left: 0x01000012, Up: 0x01000013, Right: 0x01000014, Down: 0x01000015,
  PageUp: 0x01000016, PageDown: 0x01000017, F1: 0x01000030, F2: 0x01000031, F3: 0x01000032, Menu: 0x01000055, Back: 0x01000061, Space: 0x20, Asterisk: 0x2a,
  Shift: 0x01000020, Control: 0x01000021, Alt: 0x01000023, Select: 0x01010000, Yes: 0x01010001, No: 0x01010002, MediaPlay: 0x01000080, MediaStop: 0x01000081,
  MediaPrevious: 0x01000082, MediaNext: 0x01000083, Start: 0x01000300, Plus: 0x2b, Minus: 0x2d, Equal: 0x3d, Underscore: 0x5f, BracketLeft: 0x5b,
  BracketRight: 0x5d, AsciiTilde: 0x7e, Comma: 0x2c, Period: 0x2e, Slash: 0x2f, Backslash: 0x5c, Semicolon: 0x3b, Apostrophe: 0x27,
  ...Object.fromEntries([..."ABCDEFGHIJKLMNOPQRSTUVWXYZ"].map(letter => [letter, letter.charCodeAt(0)])),
  ...Object.fromEntries([..."0123456789"].map(digit => [digit, digit.charCodeAt(0)])),
};

const SPECIFIC: ReadonlyMap<number, string> = new Map([
  [KEYS.Left, "leftPressed"], [KEYS.Right, "rightPressed"], [KEYS.Up, "upPressed"], [KEYS.Down, "downPressed"],
  [KEYS.Return, "returnPressed"], [KEYS.Enter, "enterPressed"], [KEYS.Escape, "escapePressed"], [KEYS.Back, "backPressed"],
  [KEYS.Space, "spacePressed"], [KEYS.Tab, "tabPressed"], [KEYS.Backtab, "backtabPressed"], [KEYS.Delete, "deletePressed"],
  [KEYS.Menu, "menuPressed"], [KEYS.Asterisk, "asteriskPressed"],
  ...[..."0123456789"].map((digit): [number, string] => [digit.charCodeAt(0), `digit${digit}Pressed`]),
]);

/** The `event` passed to key handlers. */
export class KeyEvent {
  accepted = false;
  readonly modifiers = 0;
  readonly count = 1;
  readonly nativeScanCode = 0;

  constructor(readonly key: number, readonly text: string, readonly isAutoRepeat: boolean) {}

  matches(key: number) {
    return this.key === key;
  }
}

/** The `Keys` attached object, whose handlers run before the item's own key handling. */
export class Keys extends QObject {
  static override readonly properties: typeof QObject.properties = { enabled: { type: "bool", value: true }, priority: { type: "int" }, forwardTo: { type: "list" } };
  static override readonly signals: typeof QObject.signals = Object.fromEntries([["pressed", ["event"]], ["released", ["event"]], ...[...SPECIFIC.values()].map(name => [name, ["event"]])]);
  static override readonly enums: typeof QObject.enums = { BeforeItem: 0, AfterItem: 1 };

  static attach(object: QObject, create: boolean) {
    return create ? object.attached("Keys", () => new Keys()) : object.attachments.get("Keys") ?? null;
  }

  deliver(event: KeyEvent, kind: "pressed" | "released") {
    if (!this.property("enabled")!.peek()) return;
    const specific = kind === "pressed" ? SPECIFIC.get(event.key) : undefined;
    const signal = specific ? this.signal(specific) : undefined;
    if (signal?.connected) {
      event.accepted = true;
      signal.emit(event);
    }
    if (!event.accepted) this.signal(kind)!.emit(event);
  }

  static dispatch(key: number, text: string, kind: "pressed" | "released" = "pressed", autoRepeat = false) {
    const event = new KeyEvent(key, text, autoRepeat);
    for (let item: Item | null = FocusManager.target(); item && !event.accepted; item = item.parent) {
      if (!item.enabled) continue;
      (item.attachments.get("Keys") as Keys | undefined)?.deliver(event, kind);
      if (!event.accepted && kind === "pressed") item.keyPressed(event);
      if (!event.accepted && kind === "pressed") (item.attachments.get("KeyNavigation") as KeyNavigation | undefined)?.navigate(event);
    }
    return event.accepted;
  }
}
QObject.install(Keys);

const NAVIGATION: ReadonlyMap<number, string> = new Map([[KEYS.Left, "left"], [KEYS.Right, "right"], [KEYS.Up, "up"], [KEYS.Down, "down"], [KEYS.Tab, "tab"], [KEYS.Backtab, "backtab"]]);

/** The `KeyNavigation` attached object: arrow and tab keys move focus to the named item. */
export class KeyNavigation extends QObject {
  static override readonly properties: typeof QObject.properties = Object.fromEntries([...["left", "right", "up", "down", "tab", "backtab"].map(name => [name, { type: "var", value: null }]), ["priority", { type: "int" }]]);
  static override readonly enums: typeof QObject.enums = { BeforeItem: 0, AfterItem: 1 };

  static attach(object: QObject, create: boolean) {
    return create ? object.attached("KeyNavigation", () => new KeyNavigation()) : object.attachments.get("KeyNavigation") ?? null;
  }

  navigate(event: KeyEvent) {
    const direction = NAVIGATION.get(event.key), target = direction ? this.property(direction)!.peek() as Item | null : null;
    if (!target) return;
    target.focus = true;
    event.accepted = true;
  }
}
QObject.install(KeyNavigation);
