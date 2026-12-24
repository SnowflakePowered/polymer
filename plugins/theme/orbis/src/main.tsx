import { render } from "solid-js/web";
import "@polymer-fe/frontend";
import "./ui/orbis.css";
import { OrbisApp } from "./app/OrbisApp";

const root = document.getElementById("root");
if (!root) throw new Error("Orbis root element is missing");

let dispose = render(() => <OrbisApp />, root);

if (import.meta.hot) {
  import.meta.hot.accept("./app/OrbisApp", module => {
    if (!module) return;
    dispose();
    const App = module.OrbisApp;
    dispose = render(() => <App />, root);
  });
  import.meta.hot.dispose(() => dispose());
}
