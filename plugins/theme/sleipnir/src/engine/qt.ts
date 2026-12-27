import { KEYS } from "../input/keys";
import { Color } from "./color";
import { BINDING } from "./object";
import { Screen } from "../items/window";

const MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const TOKENS = /yyyy|yy|MMMM|MMM|MM|M|dddd|ddd|dd|d|hh|h|HH|H|mm|m|ss|s|zzz|AP|ap|'[^']*'/g;

/** The `Qt` global object and the string helpers QML adds to JavaScript. */
export class QtGlobal {
  private static pending = new Map<Function, unknown[]>();

  static format(value: unknown, format: unknown, fallback: "date" | "time" | "datetime") {
    const date = value instanceof Date ? value : new Date(value as string);
    if (Number.isNaN(date.getTime())) return "";
    if (typeof format !== "string") return fallback === "date" ? date.toLocaleDateString() : fallback === "time" ? date.toLocaleTimeString() : date.toLocaleString();
    const pad = (number: number, size = 2) => String(number).padStart(size, "0");
    const hours = date.getHours(), twelve = hours % 12 || 12, pm = hours >= 12;
    const values: Record<string, string> = {
      yyyy: String(date.getFullYear()), yy: pad(date.getFullYear() % 100), MMMM: MONTHS[date.getMonth()], MMM: MONTHS[date.getMonth()].slice(0, 3),
      MM: pad(date.getMonth() + 1), M: String(date.getMonth() + 1), dddd: DAYS[date.getDay()], ddd: DAYS[date.getDay()].slice(0, 3),
      dd: pad(date.getDate()), d: String(date.getDate()), HH: pad(hours), H: String(hours), mm: pad(date.getMinutes()), m: String(date.getMinutes()),
      ss: pad(date.getSeconds()), s: String(date.getSeconds()), zzz: pad(date.getMilliseconds(), 3), AP: pm ? "PM" : "AM", ap: pm ? "pm" : "am",
    };
    const ampm = /ap/i.test(format);
    Object.assign(values, { hh: pad(ampm ? twelve : hours), h: String(ampm ? twelve : hours) });
    return format.replace(TOKENS, token => token.startsWith("'") ? token.slice(1, -1) : values[token]);
  }

  static callLater(callback: Function, ...args: unknown[]) {
    if (!QtGlobal.pending.size) queueMicrotask(() => {
      const calls = [...QtGlobal.pending];
      QtGlobal.pending.clear();
      for (const [call, values] of calls) call(...values);
    });
    QtGlobal.pending.set(callback, args);
  }

  static create(platform: string) {
    return {
      ...Object.fromEntries(Object.entries(KEYS).map(([name, code]) => [`Key_${name}`, code])),
      AlignLeft: 1, AlignRight: 2, AlignHCenter: 4, AlignJustify: 8, AlignTop: 0x20, AlignBottom: 0x40, AlignVCenter: 0x80, AlignCenter: 0x84,
      Horizontal: 1, Vertical: 2, AscendingOrder: 0, DescendingOrder: 1, CaseInsensitive: 0, CaseSensitive: 1, LeftToRight: 0, RightToLeft: 1,
      NoModifier: 0, ShiftModifier: 0x02000000, ControlModifier: 0x04000000, AltModifier: 0x08000000, KeypadModifier: 0x20000000,
      LeftButton: 1, RightButton: 2, MiddleButton: 4, AllButtons: 0x07ffffff, ElideLeft: 0, ElideRight: 1, ElideMiddle: 2, ElideNone: 3,
      ApplicationSuspended: 0, ApplicationHidden: 1, ApplicationInactive: 2, ApplicationActive: 4, ArrowCursor: 0, IBeamCursor: 4, WaitCursor: 3,
      PointingHandCursor: 13, OpenHandCursor: 17, ClosedHandCursor: 18, BlankCursor: 10, Window: 1, FramelessWindowHint: 0x800, WindowStaysOnTopHint: 0x40000,
      DefaultLocaleShortDate: 6, DefaultLocaleLongDate: 7, ISODate: 1, TextDate: 0, transparent: "transparent",
      platform: { os: platform }, application: { name: "Pegasus", version: "0.12.0", arguments: [], state: 4, screens: [Screen.attach()] },
      rgba: (r: number, g: number, b: number, a = 1) => new Color(Color.rgba(r, g, b, a)),
      rgb: (r: number, g: number, b: number) => new Color(Color.rgba(r, g, b)),
      hsla: (h: number, s: number, l: number, a = 1) => Color.hsla(h, s, l, a),
      hsva: (h: number, s: number, v: number, a = 1) => {
        const l = v * (1 - s / 2), saturation = l === 0 || l === 1 ? 0 : (v - l) / Math.min(l, 1 - l);
        return Color.hsla(h, saturation, l, a);
      },
      lighter: (color: unknown, factor = 1.5) => new Color(Color.scale(color, factor)),
      darker: (color: unknown, factor = 2) => new Color(Color.scale(color, factor > 0 ? 1 / factor : 1)),
      tint: (base: unknown, tint: unknown) => new Color(Color.tint(base, tint)),
      alpha: (color: unknown, alpha: number) => {
        const [r, g, b] = Color.parse(color);
        return new Color(Color.rgba(r / 255, g / 255, b / 255, alpha));
      },
      point: (x: number, y: number) => ({ x, y }),
      size: (width: number, height: number) => ({ width, height }),
      rect: (x: number, y: number, width: number, height: number) => ({ x, y, width, height }),
      vector2d: (x: number, y: number) => ({ x, y }),
      matrix4x4: (...values: unknown[]) => {
        const cells = (Array.isArray(values[0]) ? values[0] : values).map(Number);
        return Object.fromEntries(cells.slice(0, 16).map((value, index) => [`m${Math.floor(index / 4) + 1}${index % 4 + 1}`, value]));
      },
      formatDate: (date: unknown, format?: unknown) => QtGlobal.format(date, format, "date"),
      formatTime: (date: unknown, format?: unknown) => QtGlobal.format(date, format, "time"),
      formatDateTime: (date: unknown, format?: unknown) => QtGlobal.format(date, format, "datetime"),
      resolvedUrl: (url: string) => url,
      callLater: QtGlobal.callLater,
      binding: (evaluate: Function) => Object.assign(evaluate, { [BINDING]: true }),
      openUrlExternally: () => false,
      quit: () => void window.Polymer.sys.quit(),
      locale: () => ({ name: "en_US", uiLanguages: ["en-US"] }),
      fontFamilies: () => [],
      isQtObject: (value: unknown) => typeof value === "object" && value !== null,
      md5: (text: string) => text,
      btoa: (text: string) => btoa(text),
      atob: (text: string) => atob(text),
    };
  }

  static install() {
    if ("arg" in String.prototype) return;
    Object.defineProperty(String.prototype, "arg", {
      value(this: string, value: unknown) {
        const markers = [...this.matchAll(/%(\d+)/g)].map(match => Number(match[1]));
        if (!markers.length) return this;
        const lowest = Math.min(...markers);
        return this.replace(new RegExp(`%${lowest}(?!\\d)`, "g"), String(value));
      },
      configurable: true,
      writable: true,
    });
  }
}
