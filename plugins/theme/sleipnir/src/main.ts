import "@polymer-fe/frontend";
import { Shell } from "./app/shell";

const host = document.getElementById("screen");
if (!host) throw new Error("Sleipnir screen element is missing");
void new Shell(host).start().catch(error => console.error("sleipnir: failed to start", error));
