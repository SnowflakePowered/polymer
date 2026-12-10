import { render } from "solid-js/web";
import "@polymer-fe/frontend";
import "./ui/slot1.css";
import { Slot1App } from "./app/Slot1App";

const root = document.getElementById("root");
if (!root) throw new Error("SLOT-1 root element is missing");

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
