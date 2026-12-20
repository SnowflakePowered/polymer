import { DeviceStatus } from "../../data/status";
import { Component } from "../../render/component";
import { ImageInfo } from "../../render/image";
import { Color } from "@polymer-fe/theme-shell/color";
import { ThemeFiles } from "../../theme/files";
import type { ThemeElement } from "../../theme/model";
import type { Updatable } from "../data";
import { ESDE_FONT } from "./elements";

const ENTRIES = ["bluetooth", "wifi", "cellular", "battery"] as const;

/** ES-DE's system status bar: Wi-Fi, cellular and battery icons with the battery charge. */
export class EsdeSystemStatus extends Component implements Updatable {
  private unwatch = DeviceStatus.shared.watch(() => this.invalidate());

  applyTheme(element: ThemeElement) {
    super.applyTheme(element);
    if (!element.has("pos")) this.set("pos", [0.982, 0.016]);
    if (!element.has("origin")) this.set("origin", [1, 0]);
  }

  update() {}

  stop(restore: boolean) {
    this.unwatch();
    super.stop(restore);
  }

  protected measure(): [number | undefined, number | undefined] {
    return [undefined, undefined];
  }

  private entries() {
    const { battery, network } = DeviceStatus.shared;
    const requested = this.string("entries", "all").toLowerCase().split(/[\s,]+/);
    const available = { bluetooth: false, wifi: network?.connected && network.kind === "wifi", cellular: network?.connected && network.kind === "cellular", battery: battery !== null };
    return ENTRIES.filter(entry => available[entry] && (requested.includes("all") || requested.includes(entry)));
  }

  private batteryIcon() {
    const { battery, percent } = DeviceStatus.shared, level = percent ?? 100;
    return battery?.charging ? "battery_charging" : level <= 25 ? "battery_low" : level <= 60 ? "battery_medium" : level <= 90 ? "battery_high" : "battery_full";
  }

  private icon(name: string, height: number, color: string) {
    const url = ThemeFiles.url(this.string(`icon_${name}`, `theme:///esde-resources/graphics/systemstatus/${name}.svg`));
    const natural = ImageInfo.size(url);
    if (!natural) void ImageInfo.load(url).then(() => this.invalidate());
    const width = natural && natural[1] ? height * natural[0] / natural[1] : height;
    const icon = document.createElement("span");
    icon.style.cssText = `display:inline-block;flex:none;width:${width}px;height:${height}px;background-color:${color}`;
    icon.style.setProperty("mask-image", `url("${url}")`);
    icon.style.setProperty("mask-size", "100% 100%");
    return icon;
  }

  private background(height: number) {
    const background = document.createElement("div");
    const start = this.number("backgroundColor", 0), end = this.number("backgroundColorEnd", start);
    const [left, right] = (this.pair("backgroundHorizontalPadding") ?? [0, 0]).map(value => Math.min(1, Math.max(0, value)) * this.screen.width);
    const [top, bottom] = (this.pair("backgroundVerticalPadding") ?? [0, 0]).map(value => Math.min(1, Math.max(0, value)) * this.screen.height);
    const direction = this.string("backgroundGradientType", "horizontal") === "vertical" ? "to bottom" : "to right";
    background.style.cssText = `position:absolute;left:${-left}px;right:${-right}px;top:${-top}px;bottom:${-bottom}px;border-radius:${Math.min(0.5, Math.max(0, this.number("backgroundCornerRadius", 0))) * this.screen.width}px`;
    background.style.background = end === start ? Color.css(start) : `linear-gradient(${direction}, ${Color.css(start)}, ${Color.css(end)})`;
    background.hidden = !start && !end || !height;
    return background;
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    const entries = this.entries(), percent = DeviceStatus.shared.percent;
    const scale = this.screen.height > this.screen.width ? this.screen.width : this.screen.height;
    const height = Math.round(Math.min(0.5, Math.max(0.01, this.number("height", 0.035))) * scale);
    const color = Color.css(this.number("color", 0xffffffff));
    const style = this.node.style;
    style.display = this.bool("visible", true) && entries.length ? "flex" : "none";
    Object.assign(style, { alignItems: "center", whiteSpace: "nowrap", height: `${height}px`, color });
    style.gap = `${Math.round(Math.min(0.04, Math.max(0, this.number("entrySpacing", 0.005))) * this.screen.width)}px`;
    style.fontFamily = `"${this.screen.font(this.string("fontPath") || ESDE_FONT)}"`;
    style.fontSize = `${height * Math.min(1, Math.max(0.5, this.number("textRelativeScale", 0.9)))}px`;
    const nodes: Node[] = [this.background(height), ...entries.map(entry => this.icon(entry === "battery" ? this.batteryIcon() : entry, height, color))];
    if (entries.includes("battery") && percent !== null) nodes.push(document.createTextNode(`${percent}%`));
    this.node.replaceChildren(...nodes);
  }
}
