import { createEffect, createSignal, onCleanup, type Accessor } from "solid-js";
import type { InputLayout, MappingScope, ProjectionMode, ResolvedInputMapping } from "@polymer-fe/frontend";
import { MappingController } from "@polymer-fe/frontend/mapping";

export class MappingEditor {
  private readonly controller = new MappingController();
  private readonly revision = createSignal(0);

  constructor(private readonly scope: Accessor<MappingScope>, private readonly layout: Accessor<InputLayout | undefined>, readonly marksChanges: Accessor<boolean>) {
    const changed = () => this.revision[1](value => value + 1);
    this.controller.addEventListener("change", changed);
    onCleanup(() => this.controller.removeEventListener("change", changed));
    createEffect(() => [this.scope(), this.layout()] as const, ([scope, layout]) => {
      void this.controller.load(scope, layout);
    });
  }

  readonly mapping = () => { this.revision[0](); return this.controller.mapping; };
  readonly error = () => { this.revision[0](); return this.controller.error; };
  readonly rebind = () => { this.revision[0](); return this.controller.rebind; };
  readonly customized = () => { this.revision[0](); return this.controller.customized; };

  readonly label = (key: string) => this.controller.label(key);
  readonly select = (keys: readonly string[]) => this.controller.select(keys);
  readonly close = () => this.controller.close();
  readonly setMode = (mode: ProjectionMode | null) => void this.controller.setMode(mode);
  readonly reset = () => void this.controller.reset();
  readonly restore = (mapping: ResolvedInputMapping) => void this.controller.restore(mapping);
  readonly capture = (bound: string) => this.controller.capture(bound);
}
