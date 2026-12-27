import { Color } from "@polymer-fe/theme-shell/color";
import { Component, type Rect } from "./component";

export class TextComponent extends Component {
  protected content() {
    return this.string("text");
  }

  protected get bindingDefaults() {
    return this.bool("emptyTextDefaults", false);
  }

  fontSize() {
    return this.number("fontSize", 0.035) * Math.min(this.screen.width, this.screen.height);
  }

  protected measure(width: number | undefined, height: number | undefined, _parent: Rect): [number | undefined, number | undefined] {
    return [width || undefined, height || undefined];
  }

  protected singleLine() {
    const size = this.pair("size");
    const height = size ? size[1] * this.parentRect()[3] : 0;
    if (this.state.has("multiLine")) return !this.bool("multiLine", true);
    return !size || height === 0 && size[0] === 0 || height > 0 && height < this.fontSize() * 2;
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    const style = this.node.style;
    const font = this.string("fontPath");
    const text = this.content();
    const single = this.singleLine();
    style.fontFamily = font ? `"${this.screen.font(font)}"` : `"${this.screen.font("theme:///resources/ubuntu_condensed.ttf")}"`;
    style.fontSize = `${this.fontSize()}px`;
    style.lineHeight = String(this.number("lineSpacing", single ? 1.2 : 1.5));
    style.color = Color.css(this.number("color", 0x000000ff));
    style.backgroundColor = this.state.has("backgroundColor") ? Color.css(this.number("backgroundColor", 0)) : "";
    style.textAlign = this.string("alignment", "left");
    style.whiteSpace = single ? "nowrap" : "pre-wrap";
    style.textOverflow = single && !autoWidth ? "ellipsis" : "";
    style.overflow = autoWidth && autoHeight ? "" : single ? "clip visible" : "hidden";
    style.display = this.bool("visible", true) ? "flex" : "none";
    style.flexDirection = "column";
    style.justifyContent = { top: "flex-start", bottom: "flex-end" }[this.string("verticalAlignment")] ?? "center";
    const [left, top, right, bottom] = this.padding;
    style.padding = `${top}px ${right}px ${bottom}px ${left}px`;
    style.boxSizing = "border-box";
    const upper = this.bool("forceUppercase", false) ? text.toUpperCase() : text;
    if (this.node.textContent !== upper) this.node.textContent = upper;
  }
}
