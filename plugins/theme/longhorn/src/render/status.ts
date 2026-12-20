import { DeviceStatus } from "../data/status";
import { Color } from "@polymer-fe/theme-shell/color";
import { ThemeFiles } from "../theme/files";
import type { ThemeElement } from "../theme/model";
import { Component } from "./component";
import { ImageComponent } from "./image";
import { TextComponent } from "./text";

const BATTERY_ICONS = [[75, "full", "full"], [50, "at75", "75"], [25, "at50", "50"], [5, "at25", "25"]] as const;

function batteryIcon(component: Component) {
  const { battery, percent } = DeviceStatus.shared, level = percent ?? -1;
  const [, property, file] = battery?.charging ? [0, "incharge", "incharge"] : BATTERY_ICONS.find(([above]) => level > above) ?? [0, "empty", "empty"];
  return component.string(property) || `theme:///resources/battery/${file}.svg`;
}

/** Batocera's network indicator, shown while the machine has a network connection. */
export class NetworkIconComponent extends ImageComponent {
  private unwatch = DeviceStatus.shared.watch(() => this.refresh());

  applyTheme(element: ThemeElement) {
    super.applyTheme(element);
    this.refresh();
  }

  private refresh() {
    const icon = this.string("networkIcon");
    this.set("visible", !!icon && !!DeviceStatus.shared.network?.connected);
    if (icon) this.set("path", icon);
  }

  stop(restore: boolean) {
    this.unwatch();
    super.stop(restore);
  }
}

/** Batocera's battery icon, picked from the charge level. */
export class BatteryIconComponent extends ImageComponent {
  private unwatch = DeviceStatus.shared.watch(() => this.refresh());

  applyTheme(element: ThemeElement) {
    super.applyTheme(element);
    this.refresh();
  }

  private refresh() {
    const { battery } = DeviceStatus.shared;
    this.set("visible", battery !== null);
    if (battery) this.set("path", batteryIcon(this));
  }

  stop(restore: boolean) {
    this.unwatch();
    super.stop(restore);
  }
}

/** Batocera's battery charge as a percentage. */
export class BatteryTextComponent extends TextComponent {
  private unwatch = DeviceStatus.shared.watch(() => this.refresh());

  applyTheme(element: ThemeElement) {
    super.applyTheme(element);
    this.refresh();
  }

  private refresh() {
    const { battery, percent } = DeviceStatus.shared;
    this.set("visible", battery !== null && percent !== null);
    if (percent !== null) this.set("text", `${percent}%`);
  }

  stop(restore: boolean) {
    this.unwatch();
    super.stop(restore);
  }
}

/** Batocera's screen-wide indicator: network and battery icons with the battery charge, aligned in its box. */
export class BatteryIndicatorComponent extends Component {
  private unwatch = DeviceStatus.shared.watch(() => this.invalidate());

  applyTheme(element: ThemeElement) {
    super.applyTheme(element);
    if (!element.has("pos")) this.set("pos", [0.955, 0.0125]);
    if (!element.has("size")) this.set("size", [0.033, 0.033]);
  }

  stop(restore: boolean) {
    this.unwatch();
    super.stop(restore);
  }

  private icon(path: string, size: number, color: string) {
    const icon = document.createElement("span");
    icon.style.cssText = `flex:none;width:${size}px;height:${size}px;background-color:${color}`;
    icon.style.setProperty("mask-image", `url("${ThemeFiles.url(path)}")`);
    icon.style.setProperty("mask-size", "contain");
    icon.style.setProperty("mask-repeat", "no-repeat");
    icon.style.setProperty("mask-position", "center");
    return icon;
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    const { battery, network, percent } = DeviceStatus.shared, size = this.box.h;
    const color = Color.css(this.number("color", 0xffffffff));
    const alignment = this.string("horizontalAlignment", "right");
    const style = this.node.style;
    Object.assign(style, { display: this.bool("visible", true) ? "flex" : "none", alignItems: "center", whiteSpace: "nowrap", color });
    style.justifyContent = alignment === "left" ? "flex-start" : alignment === "center" ? "center" : "flex-end";
    style.gap = `${this.state.has("itemSpacing") ? this.number("itemSpacing", 0) * this.screen.width : Math.floor(this.screen.height / 200)}px`;
    style.fontFamily = `"${this.screen.font("theme:///resources/ubuntu_condensed.ttf")}"`;
    style.fontSize = `${size * 0.7}px`;
    const nodes: Node[] = [];
    if (network?.connected) nodes.push(this.icon(this.string("networkIcon") || "theme:///resources/network.svg", size, color));
    if (battery) nodes.push(this.icon(batteryIcon(this), size, color));
    if (battery && percent !== null) nodes.push(document.createTextNode(`${percent}%`));
    this.node.replaceChildren(...nodes);
  }
}
