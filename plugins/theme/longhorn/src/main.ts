import "@polymer-fe/frontend";
import { Shell } from "./app/shell";

const host = document.getElementById("screen");
if (!host) throw new Error("EmulationStation screen element is missing");
void new Shell(host).start().catch(error => console.error("es: failed to start", error));
