import type { ControllerMapping } from "@polymer-fe/frontend";
import { ControllerOrder } from "@polymer-fe/frontend/controller-order";
import { errorMessage } from "@polymer-fe/frontend/format";
import type { MenuEntry, MenuPage } from "./menu";

export type OrderHost = Readonly<{
  refresh(): void;
  close(): void;
  failed(title: string, error: unknown): void;
}>;

export type OrderPage = MenuPage & {
  readonly players: ReturnType<ControllerOrder["controllerAt"]>[];
  readonly status: string;
};

export class OrderMenu {
  private order: ControllerOrder;
  private error = "";

  constructor(private host: OrderHost, mappings: readonly ControllerMapping[]) {
    this.order = new ControllerOrder(window.Polymer.controllers, mappings);
  }

  private readonly fail = (error: unknown) => {
    this.error = errorMessage(error);
    this.host.refresh();
  };

  private readonly changed = () => this.host.refresh();
  private readonly failed = (event: Event) => this.fail((event as CustomEvent<unknown>).detail);

  private get status() {
    return this.error || (!this.order.session ? "Preparing controllers…" : this.order.discovering ? "Searching for controllers…" : "");
  }

  private get text() {
    const { order } = this;
    const players = order.slots.map((index, position) => `Player ${position + 1}: ${order.controllerAt(index)?.name ?? "waiting"}`);
    const status = this.status;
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
    this.order.removeEventListener("change", this.changed);
    this.order.removeEventListener("error", this.failed);
    void this.order.commit().catch(error => this.host.failed("Controller order", error)).finally(() => this.order.dispose());
  }

  page(): OrderPage {
    const menu = this;
    this.order.addEventListener("change", this.changed);
    this.order.addEventListener("error", this.failed);
    void this.order.start().catch(this.fail);
    return {
      title: "Controller order",
      get players() { return menu.order.slots.map(index => menu.order.controllerAt(index)); },
      get status() { return menu.status; },
      get text() { return menu.text; },
      get entries() { return menu.entries; },
      closed: () => menu.finish(),
    };
  }
}
