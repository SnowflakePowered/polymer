import { Marquee } from "./marquee";
import { Color } from "@polymer-fe/theme-shell/color";
import { Component, type Rect } from "./component";

export class TextComponent extends Component {
  private horizontal?: Marquee;
  private verticalTimer?: ReturnType<typeof setTimeout>;
  private scrollKey = "";

  stop(restore: boolean) {
    clearTimeout(this.verticalTimer);
    this.horizontal?.stop();
    this.scrollKey = "";
    super.stop(restore);
  }

  private scrollText(text: string) {
    const delay = this.number("autoScrollDelay", 6000);
    const speed = Math.max(10, this.number("autoScrollSpeed", 150));
    const mode = this.bool("singleLineScroll", false) ? "horizontal" : this.string("autoScroll");
    if (mode === "horizontal") {
      this.horizontal ??= new Marquee();
      this.horizontal.show(this.node, text, 1, this.number("autoScrollDelay", 1000), 1.5, this.number("autoScrollSpeed", 0));
      return;
    }
    this.horizontal?.stop();
    if (this.node.firstChild?.textContent !== text || !this.node.firstChild) this.node.textContent = text;
    if (mode !== "vertical") return;
    this.node.style.justifyContent = "flex-start";
    if (this.scrollKey === text) return;
    this.scrollKey = text;
    this.node.scrollTop = 0;
    clearTimeout(this.verticalTimer);
    const tick = () => {
      const end = this.node.scrollHeight - this.node.clientHeight;
      if (end <= 0) return;
      const reset = this.node.scrollTop >= end;
      this.node.scrollTop = reset ? 0 : this.node.scrollTop + 1;
      this.verticalTimer = setTimeout(tick, reset ? delay : this.node.scrollTop >= end ? 6000 : speed);
    };
    this.verticalTimer = setTimeout(tick, delay);
  }

  protected content() {
    return this.string("text");
  }

  protected get bindingDefaults() {
    return this.bool("emptyTextDefaults", false);
  }

  protected measure(width: number | undefined, height: number | undefined, _parent: Rect): [number | undefined, number | undefined] {
    return [width || undefined, height || undefined];
  }

  protected singleLine() {
    const size = this.pair("size");
    const height = size ? size[1] * this.parentRect()[3] : 0;
    if (this.bool("singleLineScroll", false) || this.string("autoScroll") === "horizontal") return true;
    if (this.state.has("multiLine")) return ["false", "0"].includes(String(this.get("multiLine")));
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
    this.glow(style);
    this.scrollText(upper);
    if (this.horizontal && !this.horizontal.scrolling) style.overflow = "visible";
    if (this.pair("reflexion")) {
      style.overflow = "visible";
      this.paintReflection(this.node, this.bool("reflexionOnFrame", false) ? this.box.h : this.node.clientHeight, upper);
    }
  }
}
