import { Color } from "@polymer-fe/theme-shell/color";
import { ThemeFiles } from "../theme/files";
import { Component, type Rect } from "./component";

export type HelpPrompt = readonly [button: string, label: string];

const icons: Readonly<Record<string, readonly [property: string, file: string]>> = {
  "up/down": ["iconUpDown", "dpad_updown"], "left/right": ["iconLeftRight", "dpad_leftright"],
  "up/down/left/right": ["iconUpDownLeftRight", "dpad_all"], a: ["iconA", "button_a"], b: ["iconB", "button_b"],
  x: ["iconX", "button_x"], y: ["iconY", "button_y"], l: ["iconL", "button_l"], r: ["iconR", "button_r"],
  lr: ["iconLR", "button_lr"], start: ["iconStart", "button_start"], select: ["iconSelect", "button_select"],
};

export class HelpComponent extends Component {
  private prompts: readonly HelpPrompt[] = [];
  private rendered = "";

  prompt(prompts: readonly HelpPrompt[]) {
    this.prompts = prompts;
    this.invalidate();
  }

  protected measure(_width: number | undefined, _height: number | undefined, _parent: Rect): [number | undefined, number | undefined] {
    return [undefined, undefined];
  }

  private fontSize() {
    return this.number("fontSize", 0.035) * Math.min(this.screen.width, this.screen.height);
  }

  private icon(button: string) {
    const [property, file] = icons[button] ?? ["", button];
    return ThemeFiles.url(this.string(property) || `theme:///resources/help/${file}.svg`);
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    if (!this.state.has("pos")) this.set("pos", [0.012, 0.9515]);
    super.paint(autoWidth, autoHeight);
    const size = this.fontSize();
    const style = this.node.style;
    style.display = this.bool("visible", true) && this.prompts.length ? "flex" : "none";
    style.alignItems = "center";
    style.whiteSpace = "nowrap";
    style.fontFamily = `"${this.screen.font(this.string("fontPath") || "theme:///resources/ubuntu_condensed.ttf")}"`;
    style.fontSize = `${size}px`;
    style.color = Color.css(this.number("textColor", 0x777777ff));
    const iconColor = Color.css(this.number("iconColor", 0x777777ff));
    const key = JSON.stringify([this.prompts, size, iconColor]);
    if (this.rendered === key) return;
    this.rendered = key;
    this.node.textContent = "";
    this.node.append(...this.prompts.flatMap(([button, label]) => {
      const icon = document.createElement("span");
      icon.style.cssText = `display:inline-block;width:${size}px;height:${size}px;margin:0 ${size * 0.25}px 0 ${size * 0.6}px;background-color:${iconColor}`;
      icon.style.setProperty("mask-image", `url("${this.icon(button)}")`);
      icon.style.setProperty("mask-size", "contain");
      icon.style.setProperty("mask-repeat", "no-repeat");
      icon.style.setProperty("mask-position", "center");
      const text = document.createElement("span");
      text.textContent = label.toUpperCase();
      return [icon, text];
    }));
  }
}
