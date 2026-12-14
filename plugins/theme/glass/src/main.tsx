import { render } from "solid-js/web";
import "@polymer-fe/frontend";
import "./ui/glass.css";
import { GlassApp } from "./app/GlassApp";

const root = document.getElementById("root");
if (!root) throw new Error("Glass root element is missing");

window.Polymer?.chrome.setStyle({
  scrim: "#00000033", surface: "#2c2c2ef5", border: "#00000000", borderWidth: 0, divider: "#ffffff14", shadow: "#00000073",
  rounding: 26, padding: 20, width: 380,
  title: { size: 15, color: "#f5f5f7" }, body: { size: 13, color: "#ebebf599" },
  align: "center", accent: "#0091ff", selection: "#0091ff", selectionText: "#ffffff",
  button: { fill: "#ffffff21", text: "#f5f5f7", stroke: "#00000000", focusFill: "#ffffff1f", focusText: "#ffffff", glass: {} },
  primary: { fill: "#0091ff", text: "#ffffff", stroke: "#00000000", focusFill: "#0091ff99", focusText: "#ffffff", glass: { tint: "#0091ff" } },
  focusRing: "#00000000", buttonRounding: 16, buttons: "inset", buttonOrder: "cancel-first",
  glass: { style: "regular" },
  choice: { rounding: 10, marker: false, badge: "#ffffff26", hover: "#ffffff0f", height: 4.6 },
}).catch(error => console.warn("glass: chrome style", error));

let dispose = render(() => <GlassApp />, root);

if (import.meta.hot) {
  import.meta.hot.accept("./app/GlassApp", module => {
    if (!module) return;
    dispose();
    const App = module.GlassApp;
    dispose = render(() => <App />, root);
  });
  import.meta.hot.dispose(() => dispose());
}
