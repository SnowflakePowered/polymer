import { createSignal } from "solid-js";

const KEY = "polymer.orbis.font";
export type FontId = "biz" | "rodin";

export const FONTS: readonly { value: FontId; label: string }[] = [
  { value: "biz", label: "BIZ UDPGothic" },
  { value: "rodin", label: "SCE Rodin" },
];

/** The typeface the whole theme is set in, kept between sessions. */
export class Font {
  private static readonly signal = createSignal<FontId>("biz");
  static readonly current = Font.signal[0];

  private static apply(font: FontId) {
    Font.signal[1](font);
    document.documentElement.setAttribute("data-font", font);
  }

  static async restore() {
    const saved = await Promise.resolve(localStorage.getItem(KEY)).catch(() => null);
    if (FONTS.some(font => font.value === saved)) Font.apply(saved as FontId);
  }

  static choose(font: FontId) {
    Font.apply(font);
    void Promise.resolve(localStorage.setItem(KEY, font)).catch(error => console.warn("orbis: font", error));
  }
}
