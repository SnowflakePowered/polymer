import type { ControllerPlayer, ControllersApi, ManagedControllerDevice } from "./polymer";

export type AssignedPlayer = ControllerPlayer & { readonly controller: ManagedControllerDevice };

export class PlayerAssignments {
  private known: ReadonlyMap<string, number>;

  constructor(private readonly controllers: ControllersApi) {
    this.known = this.assigned();
  }

  changed(): AssignedPlayer[] {
    const changed = this.controllers.players.filter((player): player is AssignedPlayer => !!player.controller && this.known.get(player.controller.id) !== player.index);
    this.known = this.assigned();
    return changed;
  }

  private assigned() {
    return new Map(this.controllers.players.flatMap(player => player.controller ? [[player.controller.id, player.index] as const] : []));
  }
}
