import { ImageInfo } from "./image";
import { EsdeVideo } from "../esde/render/elements";
import { ThemeFiles } from "../theme/files";
import type { PropertyValue, ThemeElement } from "../theme/model";
import { Color } from "@polymer-fe/theme-shell/color";

export class VideoComponent extends EsdeVideo {
  private ready = false;
  private failed = false;
  private slide = 0;

  protected configure(element: ThemeElement) {
    this.set("imageType", "snapshot");
    this.set("iterationCount", element.number("loops", 0));
    this.set("pillarboxes", false);
    this.set("fadeInType", "transparent");
    this.set("fadeInTime", element.string("effect") === "none" ? 0 : 0.25);
    this.video.addEventListener("error", () => {
      this.failed = true;
      this.frame.style.display = "none";
      this.invalidate();
    });
    this.ready = true;
    this.resolveClip();
  }

  protected source() {
    const path = this.string("snapshot");
    return path && ImageInfo.size(ThemeFiles.url(path))?.[0] !== 0 ? path : this.string("defaultSnapshot");
  }

  protected changed(name: string, value: PropertyValue) {
    if (name === "snapshot" || name === "defaultSnapshot" || name === "default") super.changed("path", value);
    if (this.ready && ["clip", "path", "default", "enabled", "visible"].includes(name)) this.resolveClip();
  }

  private resolveClip() {
    const path = this.string("path");
    const random = path.startsWith("{random");
    const source = (!random && path) || this.string("clip") || this.string("default");
    this.failed = !source;
    this.video.toggleAttribute("data-playlist", random);
    this.set("iterationCount", random ? 1 : this.number("loops", 0));
    this.playClip(source && this.bool("enabled", true) && this.bool("visible", true) ? ThemeFiles.url(source) : "");
  }

  protected ended() {
    if (!this.video.hasAttribute("data-playlist")) return super.ended();
    this.node.dispatchEvent(new Event("playlistnext"));
    void this.video.play().catch(() => undefined);
  }

  protected fade() {
    super.fade();
    this.invalidate();
    const effect = this.string("effect");
    const direction = { slideRight: [-1, 0], slideLeft: [1, 0], slideUp: [0, 1], slideDown: [0, -1] }[effect];
    if (!direction) return;
    const start = performance.now();
    const step = (now: number) => {
      const remaining = Math.max(0, 1 - (now - start) / 250) ** 2 * 100;
      this.frame.style.transform = `translate(${direction[0] * remaining}%, ${direction[1] * remaining}%)`;
      if (remaining) this.slide = requestAnimationFrame(step);
    };
    this.slide = requestAnimationFrame(step);
  }

  protected reset() {
    cancelAnimationFrame(this.slide);
    super.reset();
    this.invalidate();
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    const snapshot = this.bool(this.failed ? "showSnapshotNoVideo" : "showSnapshotDelay", true);
    this.tint.style.display = this.source() && snapshot && this.frame.style.display === "none" ? "" : "none";
    const radius = this.number("roundCorners", 0);
    this.frame.style.borderRadius = this.tint.style.borderRadius;
    this.video.setAttribute("data-corner-radius", String(radius < 1 ? radius * Math.min(...this.size) : radius));
    this.frame.style.opacity = String(Color.alpha(this.number("color", 0xffffffff)));
  }
}
