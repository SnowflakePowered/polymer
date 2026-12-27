import { createContext, createTrackedEffect, useContext, type Accessor, type ParentProps } from "solid-js";
import { palette, type ColorMode, type Tone } from "./palette";

const gothic = new URL(`${import.meta.env.BASE_URL}fonts/${import.meta.env.HORIZON_FONT}`, location.href).href;
const CHROME_TONES = { light: { scrim: "#0000005c", shadow: "#00000029" }, dark: { scrim: "#0000008c", shadow: "#00000073" } } as const;

export { palette, type ColorMode, type Tone } from "./palette";

const ColorModeContext = createContext<Accessor<ColorMode>>((): ColorMode => "light");

export function ColorModeProvider(props: ParentProps<{ mode: ColorMode }>) {
  createTrackedEffect(() => document.documentElement.setAttribute("data-color-mode", props.mode));
  createTrackedEffect(() => {
    const tones = palette[props.mode], button = { fill: "#00000000", text: tones.action, stroke: "#00000000" };
    window.Polymer.chrome.setStyle({
      ...CHROME_TONES[props.mode], surface: tones.overlay, border: "#00000000", borderWidth: 0, divider: tones.divider,
      rounding: 16, padding: 24, width: 576,
      title: { font: gothic, size: 28, color: tones.text }, body: { font: gothic, size: 17, color: tones.muted },
      titleUnderline: true, accent: tones.action, selection: tones.panel, selectionText: tones.action,
      button, primary: button, focusRing: tones.focus, buttons: "bar", buttonOrder: "cancel-first",
    }).catch(error => console.warn("horizon: chrome style", error));
  });
  return <ColorModeContext value={() => props.mode}>{props.children}</ColorModeContext>;
}

export function useColorMode() { return useContext(ColorModeContext); }

export function useTone(tone: () => Tone) {
  const mode = useColorMode();
  return () => palette[mode()][tone()];
}
