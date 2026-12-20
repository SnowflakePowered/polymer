import { QObject } from "../engine/object";
import type { Item } from "../items/item";
import { KEYS, type KeyEvent } from "../input/keys";
import { ListView } from "./listview";
import { ViewAttached } from "./view";

/** QtQuick `GridView`: fixed-size cells laid out in rows (`FlowLeftToRight`) or columns (`FlowTopToBottom`). */
export class GridView extends ListView {
  static override readonly properties: typeof QObject.properties = {
    cellWidth: { type: "real", value: 100 }, cellHeight: { type: "real", value: 100 }, flow: { type: "int" },
  };
  static override readonly methods: typeof QObject.methods = ["moveCurrentIndexLeft", "moveCurrentIndexRight", "moveCurrentIndexUp", "moveCurrentIndexDown"];
  static override readonly enums: typeof QObject.enums = { FlowLeftToRight: 0, FlowTopToBottom: 1 };
  protected override readonly attachedName = "GridView";

  static override attach(object: QObject) {
    return ViewAttached.find(object, "GridView");
  }

  protected override get vertical() {
    return this.property("flow")!.get() === 0;
  }

  private cell(name: "cellWidth" | "cellHeight") {
    return this.property(name)!.get() as number;
  }

  protected override perLine() {
    const vertical = this.vertical, extent = this.property(vertical ? "width" : "height")!.get() as number;
    return Math.max(1, Math.floor(extent / this.cell(vertical ? "cellWidth" : "cellHeight")));
  }

  protected override stride(): [number, number] {
    const size = this.cell(this.vertical ? "cellHeight" : "cellWidth");
    return [size, Math.max(1, size)];
  }

  protected override place(item: Item, index: number, offset: number) {
    const vertical = this.vertical, cross = (index % this.perLine()) * this.cell(vertical ? "cellWidth" : "cellHeight");
    item.property(vertical ? "x" : "y")!.store(cross);
    item.property(vertical ? "y" : "x")!.store(offset);
  }

  private jump(delta: number) {
    const count = this.count, index = this.currentIndex + delta;
    if (index < 0 || index >= count) {
      if (!this.property("keyNavigationWraps")!.peek() || !count) return false;
      this.currentIndex = (index + count) % count;
      return true;
    }
    this.currentIndex = index;
    return true;
  }

  moveCurrentIndexLeft() {
    return this.jump(this.vertical ? -1 : -this.perLine());
  }

  moveCurrentIndexRight() {
    return this.jump(this.vertical ? 1 : this.perLine());
  }

  moveCurrentIndexUp() {
    return this.jump(this.vertical ? -this.perLine() : -1);
  }

  moveCurrentIndexDown() {
    return this.jump(this.vertical ? this.perLine() : 1);
  }

  override keyPressed(event: KeyEvent) {
    if (!this.property("keyNavigationEnabled")!.peek()) return;
    const moves: Partial<Record<number, () => boolean>> = {
      [KEYS.Left]: () => this.moveCurrentIndexLeft(), [KEYS.Right]: () => this.moveCurrentIndexRight(),
      [KEYS.Up]: () => this.moveCurrentIndexUp(), [KEYS.Down]: () => this.moveCurrentIndexDown(),
    };
    const move = moves[event.key];
    if (move) event.accepted = move();
  }
}
QObject.install(GridView);
