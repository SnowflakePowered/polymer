import { render } from "solid-js/web";
import "@polymer-fe/frontend";
import "./ui/glass.css";
import { GlassApp } from "./app/GlassApp";

const root = document.getElementById("root");
if (!root) throw new Error("Glass root element is missing");
if (window.Polymer?.meta.debug) document.body.setAttribute("data-debug", "true");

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
