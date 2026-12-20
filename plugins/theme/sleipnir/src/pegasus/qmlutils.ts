import { Animator } from "../animation/animation";
import { QObject } from "../engine/object";
import { Cell, Effect } from "../engine/reactive";
import { Flickable } from "../items/flickable";
import { MouseArea } from "../items/mouse";

/** Pegasus' `qrc:/qmlutils` `AutoScroll`: a clipped Flickable that pauses, scrolls to the end, pauses and scrolls back, forever. */
export class AutoScroll extends Flickable {
  static override readonly properties: typeof QObject.properties = { scrollWaitDuration: { type: "int", value: 3000 }, pixelsPerSecond: { type: "int", value: 26 }, targetY: { type: "int" }, clip: { type: "bool", value: true } };
  static override readonly methods: typeof QObject.methods = ["stopScroll", "restartScroll", "recalcAnimation"];
  private startedAt = 0;
  private cycle = new Effect(() => this.recalcAnimation(), "autoscroll");

  constructor() {
    super();
    this.property("contentWidth")!.bind(() => this.property("width")!.get(), "autoscroll width");
    this.property("contentHeight")!.bind(() => this.content.childrenRect.height, "autoscroll height");
    this.signal("movementStarted")!.connect(() => Animator.remove(this));
    this.property("targetY")!.bind(() => Math.max((this.property("contentHeight")!.get() as number) - (this.property("height")!.get() as number), 0), "autoscroll target");
  }

  recalcAnimation() {
    const target = this.property("targetY")!.get() as number;
    this.property("pixelsPerSecond")!.get();
    this.property("scrollWaitDuration")!.get();
    Cell.untracked(() => {
      this.property("contentY")!.store(0);
      if (target > 0) this.restartScroll();
      else this.stopScroll();
    });
  }

  stopScroll() {
    Animator.remove(this);
    this.property("contentY")!.store(0);
  }

  restartScroll() {
    this.startedAt = performance.now();
    Animator.add(this);
  }

  tick(now: number) {
    const target = this.property("targetY")!.peek() as number, wait = this.property("scrollWaitDuration")!.peek() as number;
    const down = target / Math.max(1, this.property("pixelsPerSecond")!.peek() as number) * 1000, phases = [wait, down, wait, 1000];
    let elapsed = (now - this.startedAt) % phases.reduce((sum, phase) => sum + phase, 0);
    const values = [() => 0, (t: number) => target * t, () => target, (t: number) => target * (1 - t)];
    for (const [index, phase] of phases.entries()) {
      if (elapsed < phase) return this.property("contentY")!.store(values[index](phase ? elapsed / phase : 1));
      elapsed -= phase;
    }
  }

  override componentComplete() {
    super.componentComplete();
    this.cycle.evaluate();
  }

  override destroy() {
    Animator.remove(this);
    this.cycle.dispose();
    super.destroy();
  }
}
QObject.install(AutoScroll);

/** Pegasus' `qrc:/qmlutils` `HorizontalSwipeArea`: a MouseArea that reports a horizontal drag past `minSwipeLength` once per press. */
export class HorizontalSwipeArea extends MouseArea {
  static override readonly properties: typeof QObject.properties = { minSwipeLength: { type: "real", value: 20 }, startX: { type: "real" }, lastX: { type: "real" }, active: { type: "bool" }, propagateComposedEvents: { type: "bool", value: true } };
  static override readonly signals: typeof QObject.signals = { swipeLeft: [], swipeRight: [] };

  constructor() {
    super();
    this.signal("pressed")!.connect((mouse: { x: number }) => Object.assign(this, { startX: mouse.x, lastX: mouse.x, active: true }));
    this.signal("positionChanged")!.connect((mouse: { x: number }) => this.swipe(mouse.x));
  }

  private swipe(x: number) {
    if (!this.property("active")!.peek()) return;
    const diff = x - (this.property("startX")!.peek() as number), length = this.property("minSwipeLength")!.peek() as number;
    if (Math.abs(diff) <= length) return;
    this.property("active")!.store(false);
    this.signal(diff < 0 ? "swipeLeft" : "swipeRight")!.emit();
  }
}
QObject.install(HorizontalSwipeArea);
