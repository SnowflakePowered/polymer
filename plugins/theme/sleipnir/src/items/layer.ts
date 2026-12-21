import { QmlComponent } from "../engine/builder";
import { QObject } from "../engine/object";
import { Cell, Effect } from "../engine/reactive";
import type { Item } from "./item";

export type Paint = Readonly<Record<string, string>>;
type LayerEffect = QObject & { layerPaint(): Paint; attachLayer(host: Item | null): void };

/** The `layer` group of an `Item`: an enabled `layer.effect` is applied to the item and its children instead of being drawn on its own. */
export class LayerGroup extends QObject {
  static override readonly properties: typeof QObject.properties = {
    enabled: { type: "bool" }, effect: { type: "Component", value: null }, smooth: { type: "bool" }, mipmap: { type: "bool" },
    samplerName: { type: "string", value: "source" }, textureSize: { type: "var" }, sourceRect: { type: "var" }, format: { type: "int" },
    wrapMode: { type: "int" }, samples: { type: "int" }, textureMirroring: { type: "int" }, live: { type: "bool", value: true },
  };
  private applied: LayerEffect | null = null;
  private watcher = new Effect(() => this.update(), "layer");

  constructor(private readonly host: Item) {
    super();
    if (host.completed) this.watcher.evaluate();
  }

  start() {
    this.watcher.evaluate();
  }

  private update() {
    const enabled = this.property("enabled")!.get(), component = this.property("effect")!.get();
    Cell.untracked(() => {
      this.detach();
      if (enabled && component instanceof QmlComponent) {
        const effect = component.create(null, null, object => (object as Partial<LayerEffect>).attachLayer?.(this.host)) as Partial<LayerEffect>;
        if (effect.layerPaint) this.applied = effect as LayerEffect;
        else effect.destroy?.();
      }
      this.host.repaint();
    });
  }

  private detach() {
    this.applied?.attachLayer(null);
    this.applied?.destroy();
    this.applied = null;
  }

  paint(): Paint {
    return this.applied?.layerPaint() ?? {};
  }

  override destroy() {
    this.watcher.dispose();
    this.detach();
    super.destroy();
  }
}
QObject.install(LayerGroup);
