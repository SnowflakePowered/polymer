import { QObject } from "../engine/object";
import { Item } from "./item";

/** QtQuick `AnimatedSprite`: steps through a row of frames in a sprite sheet. */
export class AnimatedSprite extends Item {
  static override readonly properties: typeof QObject.properties = {
    source: { type: "url" }, frameWidth: { type: "int" }, frameHeight: { type: "int" }, frameX: { type: "int" }, frameY: { type: "int" },
    frameCount: { type: "int", value: 1 }, frameDuration: { type: "int", value: -1 }, frameRate: { type: "real", value: -1 }, frameSync: { type: "bool" },
    interpolate: { type: "bool", value: true }, loops: { type: "int", value: -1 }, running: { type: "bool", value: true }, paused: { type: "bool" },
    reverse: { type: "bool" }, currentFrame: { type: "int" }, finishBehavior: { type: "int" },
  };
  static override readonly signals: typeof QObject.signals = { finished: [] };
  static override readonly methods: typeof QObject.methods = ["start", "stop", "pause", "resume", "restart", "advance"];
  static override readonly enums: typeof QObject.enums = { Infinite: -1, FinishAtInitialFrame: 0, FinishAtFinalFrame: 1 };
  private timer = 0;
  private played = 0;

  start() {
    this.property("running")!.set(true);
  }

  stop() {
    this.property("running")!.set(false);
  }

  pause() {
    this.property("paused")!.set(true);
  }

  resume() {
    this.property("paused")!.set(false);
  }

  restart() {
    this.played = 0;
    this.property("currentFrame")!.set(0);
    this.start();
  }

  advance(frames = 1) {
    const count = Math.max(1, this.read<number>("frameCount")), next = this.read<number>("currentFrame") + (this.read<boolean>("reverse") ? -frames : frames);
    const wrapped = (next % count + count) % count, loops = this.read<number>("loops");
    if (wrapped !== next) this.played++;
    if (loops >= 0 && this.played >= loops) return this.finish();
    this.property("currentFrame")!.set(wrapped);
  }

  private finish() {
    this.property("running")!.set(false);
    if (this.read<number>("finishBehavior") === 0) this.property("currentFrame")!.set(0);
    this.signal("finished")!.emit();
  }

  private schedule() {
    clearInterval(this.timer);
    this.timer = 0;
    if (!this.completed || !this.read<boolean>("running") || this.read<boolean>("paused")) return;
    const duration = this.read<number>("frameDuration"), rate = this.read<number>("frameRate");
    this.timer = setInterval(() => this.advance(), duration > 0 ? duration : rate > 0 ? 1000 / rate : 100) as unknown as number;
  }

  protected override paint() {
    super.paint();
    const frameWidth = this.read<number>("frameWidth") || this.width, frameHeight = this.read<number>("frameHeight") || this.height;
    const scaleX = this.width / Math.max(1, frameWidth), scaleY = this.height / Math.max(1, frameHeight), source = this.read<string>("source");
    const offsetX = this.read<number>("frameX") + this.read<number>("currentFrame") * frameWidth, offsetY = this.read<number>("frameY");
    this.css("background-image", source ? `url("${source}")` : "none");
    this.css("background-repeat", "no-repeat");
    this.css("background-size", `${(this.read<number>("frameX") + this.read<number>("frameCount") * frameWidth) * scaleX}px ${(offsetY + frameHeight) * scaleY}px`);
    this.css("background-position", `${-offsetX * scaleX}px ${-offsetY * scaleY}px`);
    this.css("image-rendering", this.read<boolean>("interpolate") ? "auto" : "pixelated");
  }

  override changed(name: string) {
    super.changed(name);
    if (name === "running" || name === "paused" || name === "frameDuration" || name === "frameRate") this.schedule();
  }

  override componentComplete() {
    super.componentComplete();
    this.schedule();
  }

  override destroy() {
    clearInterval(this.timer);
    super.destroy();
  }
}
QObject.install(AnimatedSprite);
