import type { ControllerMapping } from "@polymer-fe/frontend";
import { ControllerOrder } from "@polymer-fe/frontend/controller-order";
import type { MenuEntry, MenuPage } from "./menu";

const NAVIGATION_KEYS = new Set(["Escape", "Enter", "Tab", " ", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Shift", "PageUp", "PageDown", "F1"]);

export type OrderHost = Readonly<{
  refresh(): void;
  close(): void;
  failed(title: string, error: unknown): void;
}>;

export class OrderMenu {
  private order: ControllerOrder;
  private error = "";

  constructor(private host: OrderHost, mappings: readonly ControllerMapping[]) {
    this.order = new ControllerOrder(window.Polymer.controllers, mappings);
  }

  private readonly fail = (error: unknown) => {
    this.error = error instanceof Error ? error.message : String(error);
    this.host.refresh();
  };

  private readonly changed = () => this.host.refresh();

  private readonly failed = (event: Event) => this.fail((event as CustomEvent<unknown>).detail);

  private readonly keyboard = (event: KeyboardEvent) => {
    const { order } = this;
    if (window.Polymer.controllers.availability.keyboardMouse !== "available" || NAVIGATION_KEYS.has(event.key) || event.repeat || !order.session || order.players.some(player => player.controller?.id === "keyboardMouse")) return;
    void order.join({ kind: "keyboardMouse" }).catch(this.fail);
  };

  private get text() {
    const { order } = this;
    const players = order.slots.map((index, position) => `Player ${position + 1}: ${order.controllerAt(index)?.name ?? "waiting"}`);
    const status = this.error || (!order.session ? "Preparing controllers…" : order.discovering ? "Searching for controllers…" : "");
    return ["Press a button on each controller in the order players should join. Press any key to join with the keyboard.", "", ...players, ...status ? ["", status] : []].join("\n");
  }

  private get entries(): MenuEntry[] {
    const { order } = this;
    const entries: MenuEntry[] = [];
    if (order.groups.length > 1) entries.push({
      kind: "choice", label: "Joining", value: order.lesserGroup ?? "",
      choices: order.groups.map((group, index) => ({ value: index === 0 ? "" : group[0].target.group, label: group[0].target.group })),
      change: value => order.setLesserGroup(value || null),
    });
    for (const candidate of order.candidates) entries.push({ kind: "action", label: candidate.pairing ? `${candidate.name} (pairing…)` : `Connect ${candidate.name}`, run: () => void order.connect(candidate.id).catch(this.fail) });
    entries.push({ kind: "action", label: "Done", run: () => this.host.close() });
    return entries;
  }

  private finish() {
    window.removeEventListener("keydown", this.keyboard);
    this.order.removeEventListener("change", this.changed);
    this.order.removeEventListener("error", this.failed);
    void this.order.commit().catch(error => this.host.failed("Controller order", error)).finally(() => this.order.dispose());
  }

  page(): MenuPage {
    const menu = this;
    this.order.addEventListener("change", this.changed);
    this.order.addEventListener("error", this.failed);
    window.addEventListener("keydown", this.keyboard);
    void this.order.start().catch(this.fail);
    return {
      title: "Controller order",
      get text() { return menu.text; },
      get entries() { return menu.entries; },
      closed: () => menu.finish(),
    };
  }
}
