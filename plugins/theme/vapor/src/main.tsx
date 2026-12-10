import { EnvironmentProvider } from "@ark-ui/solid";
import { render } from "solid-js/web";
import "@polymer-fe/frontend";
import "./ui/vapor.css";
import { VaporApp } from "./app/VaporApp";
import roboto from "./assets/fonts/Roboto.ttf?url";

const root = document.getElementById("root");
if (!root) throw new Error("Vapor root element is missing");

if (window.Polymer?.meta.debug) document.body.setAttribute("data-debug", "true");

window.Polymer?.chrome.setStyle({
  scrim: "#000000e0", surface: "#0e141b", border: "#23262e", borderWidth: 2, divider: "#00000000", shadow: "#00000000",
  rounding: 0, padding: 36, width: 660,
  title: { font: roboto, size: 22, color: "#ffffff" }, body: { font: roboto, size: 16, color: "#dcdedf" },
  accent: "#1a9fff", selection: "#3d4450", selectionText: "#ffffff",
  button: { fill: "#ffffff26", text: "#dcdedf", stroke: "#00000000", focusFill: "#ffffff", focusText: "#23262e" },
  primary: { fill: "#ffffff26", text: "#dcdedf", stroke: "#00000000", focusFill: "#1a9fff", focusText: "#ffffff" },
  focusRing: "#00000000", buttonRounding: 2,
}).catch(error => console.warn("vapor: chrome style", error));

let dispose = render(() => <EnvironmentProvider value={() => document}><VaporApp /></EnvironmentProvider>, root);

if (import.meta.hot) {
  import.meta.hot.accept("./app/VaporApp", module => {
    if (!module) return;
    dispose();
    const App = module.VaporApp;
    dispose = render(() => <EnvironmentProvider value={() => document}><App /></EnvironmentProvider>, root);
  });
  import.meta.hot.dispose(() => dispose());
}
