import { Color } from "@polymer-fe/theme-shell/color";
import { ThemeFiles } from "../theme/files";
import type { PropertyValue } from "../theme/model";
import { Component, type Rect } from "./component";
import { ImageComponent, ImageInfo } from "./image";
import { TextComponent } from "./text";

export class RectangleComponent extends Component {
  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    const style = this.node.style;
    style.backgroundColor = Color.css(this.number("color", 0));
    const border = this.number("borderSize", 0);
    style.border = border ? `${border}px solid ${Color.css(this.number("borderColor", 0))}` : "";
    style.boxSizing = "border-box";
    const radius = this.number("roundCorners", 0);
    style.borderRadius = radius ? `${radius < 1 ? radius * Math.min(this.box.w, this.box.h) : radius}px` : "";
  }
}

export class NinePatchComponent extends Component {
  private cells: HTMLElement[] = [];

  protected changed(name: string) {
    if (name !== "path") return;
    const url = ThemeFiles.url(this.string("path"));
    if (!ImageInfo.size(url)) void ImageInfo.load(url).then(() => this.invalidate());
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    const path = this.string("path");
    const url = path ? ThemeFiles.url(path) : "";
    const natural = url ? ImageInfo.size(url) : undefined;
    if (!natural || natural[0] === 0) return;
    if (this.cells.length === 0) {
      this.cells = Array.from({ length: 9 }, () => {
        const cell = document.createElement("div");
        cell.style.position = "absolute";
        this.node.prepend(cell);
        return cell;
      });
    }
    const corner = this.pair("cornerSize") ?? [16, 16];
    const [iw, ih] = natural;
    const [cx, cy] = [Math.min(corner[0], iw / 2), Math.min(corner[1], ih / 2)];
    const [left, top, right, bottom] = this.padding;
    const [w, h] = [this.box.w - left - right, this.box.h - top - bottom];
    const source = [[0, cx, iw - cx, iw], [0, cy, ih - cy, ih]];
    const target = [[left, left + cx, left + w - cx, left + w], [top, top + cy, top + h - cy, top + h]];
    const center = this.number("centerColor", this.number("color", 0xffffffff));
    const edge = this.number("edgeColor", this.number("color", 0xffffffff));
    this.cells.forEach((cell, index) => {
      const column = index % 3, row = Math.floor(index / 3);
      const [sx, sw] = [source[0][column], source[0][column + 1] - source[0][column]];
      const [sy, sh] = [source[1][row], source[1][row + 1] - source[1][row]];
      const [tx, tw] = [target[0][column], Math.max(0, target[0][column + 1] - target[0][column])];
      const [ty, th] = [target[1][row], Math.max(0, target[1][row + 1] - target[1][row])];
      const [scaleX, scaleY] = [sw > 0 ? tw / sw : 0, sh > 0 ? th / sh : 0];
      const style = cell.style;
      style.left = `${tx}px`; style.top = `${ty}px`; style.width = `${tw}px`; style.height = `${th}px`;
      style.backgroundColor = Color.css(index === 4 ? center : edge);
      style.setProperty("mask-image", `url("${url}")`);
      style.setProperty("mask-size", `${iw * scaleX}px ${ih * scaleY}px`);
      style.setProperty("mask-position", `${-sx * scaleX}px ${-sy * scaleY}px`);
      style.setProperty("mask-repeat", "no-repeat");
    });
  }
}

export class RatingComponent extends Component {
  private stars: HTMLElement[] = [];

  protected measure(width: number | undefined, height: number | undefined, _parent: Rect): [number | undefined, number | undefined] {
    const h = height || (width ? width / 5 : 0);
    return [h * 5, h];
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    if (this.stars.length === 0) {
      this.stars = Array.from({ length: 10 }, () => {
        const star = document.createElement("div");
        star.style.position = "absolute";
        this.node.appendChild(star);
        return star;
      });
    }
    const value = Math.max(0, Math.min(1, this.number("value", 0)));
    const size = this.box.h;
    const filled = ThemeFiles.url(this.string("filledPath", "theme:///resources/star_filled.svg"));
    const unfilled = ThemeFiles.url(this.string("unfilledPath", "theme:///resources/star_unfilled.svg"));
    this.stars.forEach((star, index) => {
      const fill = index >= 5, slot = index % 5;
      const portion = fill ? Math.max(0, Math.min(1, value * 5 - slot)) : 1;
      const style = star.style;
      style.left = `${slot * size}px`; style.top = "0"; style.width = `${size * portion}px`; style.height = `${size}px`;
      style.backgroundColor = Color.css(fill ? this.number("color", 0xffffffff) : this.number("unfilledColor", this.number("color", 0xffffffff)));
      style.setProperty("mask-image", `url("${fill ? filled : unfilled}")`);
      style.setProperty("mask-size", `${size}px ${size}px`);
      style.setProperty("mask-repeat", "no-repeat");
    });
  }
}

export class StackPanelComponent extends Component {
  get flow() {
    return this.string("orientation") === "vertical" ? "vertical" : "horizontal";
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    const style = this.node.style, horizontal = this.flow === "horizontal";
    const separator = this.number("separator", 0);
    const gap = separator > 0 && separator < 1 ? separator * (horizontal ? this.box.h : this.box.w) : separator;
    if (style.display !== "none") style.display = "flex";
    style.flexDirection = `${horizontal ? "row" : "column"}${this.bool("reverse", false) ? "-reverse" : ""}`;
    style.gap = `${gap}px`;
    style.overflow = this.bool("clipChildren", true) ? "hidden" : "";
  }
}

export class DateTimeComponent extends TextComponent {
  static relative(date: Date) {
    const seconds = Math.max(0, Math.floor((Date.now() - date.getTime()) / 1000));
    const [amount, unit] = seconds >= 86400 ? [Math.floor(seconds / 86400), "day"] : seconds >= 3600 ? [Math.floor(seconds / 3600), "hour"]
      : seconds >= 60 ? [Math.floor(seconds / 60), "minute"] : [seconds, "second"];
    return `${amount} ${unit}${amount === 1 ? "" : "s"} ago`;
  }

  protected content() {
    const value = this.string("value");
    if (this.bool("displayRelative", false)) {
      const match = /^(\d{4})(\d{2})(\d{2})T(\d{2})(\d{2})(\d{2})/.exec(value);
      return match ? DateTimeComponent.relative(new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3]), Number(match[4]), Number(match[5]), Number(match[6]))) : "never";
    }
    const match = /^(\d{4})(\d{2})(\d{2})(?:T(\d{2})(\d{2})(\d{2}))?/.exec(value) ?? /^(\d{4})-(\d{2})-(\d{2})/.exec(value);
    if (!match) return value ? value : "unknown";
    const [, year, month, day, hour = "00", minute = "00", second = "00"] = match;
    const parts: Record<string, string> = { Y: year, m: month, d: day, H: hour, M: minute, S: second, y: year.slice(2) };
    return this.string("format", "%m/%d/%Y").replace(/%([YmdHMSy])/g, (_, key: string) => parts[key]);
  }
}

export class VideoComponent extends ImageComponent {
  protected source() {
    return this.string("snapshot") || this.string("defaultSnapshot");
  }

  protected changed(name: string, value: PropertyValue) {
    super.changed(name === "snapshot" || name === "defaultSnapshot" ? "path" : name, value);
  }
}
