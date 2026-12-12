import { render } from "solid-js/web";
import "@polymer-fe/frontend";
import "./ui/slot1.css";
import { Slot1App } from "./app/Slot1App";

const root = document.getElementById("root");
if (!root) throw new Error("SLOT-1 root element is missing");

const font = (file: string) => new URL(`/fonts/${file}`, location.href).href;
window.Polymer?.chrome.setStyle({
  scrim: "#00000040", surface: "#f3f3f3", border: "#00000000", borderWidth: 0, divider: "#dcdcdc", shadow: "#00000059",
  rounding: 16, padding: 10, width: 416,
  title: { font: font("DepartureMono-Regular.ttf"), size: 18, color: "#1d1d1f" }, body: { font: font("DepartureMono-Regular.ttf"), size: 14, color: "#6f6f73" },
  align: "center", accent: "#12c6ef", selection: "#000000", selectionText: "#ffffff",
  button: { fill: "#6e6e6e8c", text: "#ffffff", stroke: "#00000000", focusFill: "#000000", focusText: "#ffffff" },
  primary: { fill: "#24d49a", text: "#ffffff", stroke: "#00000000", focusFill: "#000000", focusText: "#ffffff" },
  focusRing: "#00000000", buttonRounding: 9,
}).catch(error => console.warn("slot1: chrome style", error));

let dispose = render(() => <Slot1App />, root);

if (import.meta.hot) {
  import.meta.hot.accept("./app/Slot1App", module => {
    if (!module) return;
    dispose();
    const App = module.Slot1App;
    dispose = render(() => <App />, root);
  });
  import.meta.hot.dispose(() => dispose());
}
