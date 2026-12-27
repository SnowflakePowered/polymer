import { Color } from "@polymer-fe/theme-shell/color";
import { ThemeFiles } from "../../theme/files";
import type { ThemeElement } from "../../theme/model";
import { Component, type Rect } from "../../render/component";
import type { HelpPrompt } from "../../render/help";
import { ImageComponent, ImageInfo } from "../../render/image";
import { DateTimeComponent } from "../../render/shapes";
import { TextComponent } from "../../render/text";
import { EsdeMedia, type EsdeData, type Updatable } from "../data";

export const ESDE_FONT = "theme:///esde-resources/fonts/Akrobat-Regular.ttf";

export class EsdeImage extends ImageComponent implements Updatable {
  private faded = 1;
  private opaque = 1;
  private scrollFade = 0;

  applyTheme(element: ThemeElement) {
    super.applyTheme(element);
    const renames: Record<string, string> = { flipHorizontal: "flipX", flipVertical: "flipY", cropSize: "minSize", defaultImage: "default" };
    for (const [from, to] of Object.entries(renames)) {
      const value = element.properties.get(from);
      if (value !== undefined) this.set(to, value);
    }
    const radius = element.number("cornerRadius", element.number("videoCornerRadius", 0));
    if (radius > 0) this.set("roundCorners", Math.max(1, radius * this.screen.width));
    if (!element.has("gradientType")) this.set("gradientType", "horizontal");
  }

  update(data: EsdeData) {
    const types = this.string("imageType");
    if (!types) return;
    const path = EsdeMedia.url(EsdeMedia.game(data, this), types);
    if (path !== this.string("path") && this.bool("scrollFadeIn", false)) this.fadeIn();
    this.set("path", path);
  }

  private fadeIn() {
    cancelAnimationFrame(this.scrollFade);
    const started = performance.now();
    const step = (now: number) => {
      this.faded = Math.min(1, (now - started) / 250);
      this.tint.style.opacity = String(this.opaque * this.faded);
      if (this.faded < 1) this.scrollFade = requestAnimationFrame(step);
    };
    step(started);
  }

  protected filter() {
    const offset = 0.3 * this.number("brightness", 0), saturation = this.number("saturation", 1);
    const brightness = offset > 0 ? `contrast(${1 / (1 + 2 * offset)}) brightness(${1 + 2 * offset})`
      : offset < 0 ? `brightness(${1 / (1 - 2 * offset)}) contrast(${1 - 2 * offset})` : "";
    return [saturation === 1 ? "" : `saturate(${saturation})`, brightness].filter(Boolean).join(" ");
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    this.opaque = Number(this.tint.style.opacity || 1);
    this.tint.style.opacity = String(this.opaque * this.faded);
    this.tint.style.filter = this.filter();
    const timing = { "data-animation-speed": "speed", "data-animation-direction": "direction", "data-animation-iterations": "iterationCount" };
    for (const node of [this.tint, this.texture]) {
      for (const [attribute, property] of Object.entries(timing)) {
        const value = this.state.get(property);
        if (value === undefined) node.removeAttribute(attribute);
        else node.setAttribute(attribute, String(value));
      }
    }
  }
}

export class EsdeMarquee {
  private readonly inner = document.createElement("span");
  private readonly label = document.createElement("span");
  private readonly copy = document.createElement("span");
  private readonly reference = document.createElement("span");
  private observer: ResizeObserver | null = null;
  private host: HTMLElement | null = null;
  private key = "";
  private text = "";
  private frame = 0;
  private cycle = 0;

  get scrolling() {
    return this.cycle > 0;
  }

  show(host: HTMLElement, text: string, speed: number, delay: number, gap: number) {
    const key = JSON.stringify([text, speed, delay, gap]);
    if (host === this.host && key === this.key) {
      if (this.inner.parentNode !== host) {
        host.textContent = "";
        host.appendChild(this.inner);
      }
      return;
    }
    this.stop();
    this.host = host;
    this.key = key;
    this.text = text;
    const column = host.style.flexDirection === "column";
    this.inner.style.cssText = `display:inline-block;flex:none;white-space:pre${column ? ";align-self:flex-start" : ""}`;
    this.label.style.display = "inline-block";
    this.label.textContent = text;
    this.reference.style.cssText = "position:absolute;visibility:hidden;white-space:pre";
    this.reference.textContent = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    this.inner.replaceChildren(this.label, this.reference);
    host.textContent = "";
    host.appendChild(this.inner);
    let started = 0, rate = 0;
    const alignment = host.style.justifyContent;
    const tick = (now: number) => {
      if (this.inner.parentNode !== host) return this.stop();
      const local = (now - started) % this.cycle;
      this.inner.style.transform = `translateX(${local < delay ? 0 : -(local - delay) * rate / 1000}px)`;
      this.frame = requestAnimationFrame(tick);
    };
    const measure = () => {
      if (this.inner.parentNode !== host) return this.stop();
      const width = this.label.offsetWidth, size = this.reference.offsetWidth;
      const scroll = width > host.clientWidth && size > 0 && speed > 0;
      cancelAnimationFrame(this.frame);
      this.cycle = 0;
      this.inner.style.transform = "";
      if (column) this.inner.style.alignSelf = scroll ? "flex-start" : "";
      else host.style.justifyContent = scroll ? "flex-start" : alignment;
      if (!scroll) return this.copy.remove();
      rate = size * 0.247 * speed;
      const spacing = size * 0.247 * gap;
      this.copy.style.cssText = `display:inline-block;padding-left:${spacing}px`;
      this.copy.textContent = text;
      this.inner.appendChild(this.copy);
      this.cycle = delay + (width + spacing) / rate * 1000;
      started = performance.now();
      this.frame = requestAnimationFrame(tick);
    };
    this.observer = new ResizeObserver(measure);
    for (const node of [host, this.label, this.reference]) this.observer.observe(node);
    this.frame = requestAnimationFrame(measure);
  }

  stop() {
    cancelAnimationFrame(this.frame);
    this.observer?.disconnect();
    this.observer = null;
    if (this.host && this.inner.parentNode === this.host) this.host.textContent = this.text;
    this.host = null;
    this.key = "";
    this.cycle = 0;
    this.inner.style.transform = "";
  }
}

export class EsdeVideo extends EsdeImage {
  private readonly frame = document.createElement("div");
  private readonly video = document.createElement("video");
  private paths: readonly string[] = [];
  private clip = "";
  private timer: ReturnType<typeof setTimeout> | undefined;
  private iterations = 0;
  private suspended = false;
  private shaded = false;
  private fading = 0;

  applyTheme(element: ThemeElement) {
    super.applyTheme(element);
    this.paths = [element.string("path"), element.string("default")].map(path => path && ThemeFiles.url(path));
    this.set("path", "");
    this.set("default", element.string("defaultImage"));
    this.frame.style.cssText = "position:absolute;overflow:hidden;display:none";
    this.video.style.cssText = "position:absolute;left:0;top:0;width:100%;height:100%";
    this.video.addEventListener("loadedmetadata", () => this.invalidate());
    this.video.addEventListener("playing", () => this.fade());
    this.video.addEventListener("ended", () => this.ended());
    this.frame.appendChild(this.video);
    this.node.appendChild(this.frame);
  }

  update(data: EsdeData) {
    super.update(data);
    const [fixed, fallback] = this.paths;
    const source = fixed || EsdeMedia.url(EsdeMedia.game(data, this), "video") || fallback;
    if (source === this.clip) return;
    this.clip = source;
    this.reset();
    this.schedule();
  }

  suspend(active: boolean) {
    if (active === this.suspended) return;
    this.suspended = active;
    const video = this.video;
    if (!video.getAttribute("src")) return void (clearTimeout(this.timer), this.schedule());
    if (active) video.pause();
    else if (!video.ended) void video.play().catch(() => undefined);
  }

  private schedule() {
    if (!this.clip || this.suspended) return;
    const delay = this.string("imageType") ? this.number("delay", 1.5) : 0;
    this.timer = setTimeout(() => this.start(), delay * 1000);
  }

  private start() {
    const video = this.video;
    video.toggleAttribute("loop", this.number("iterationCount", 0) === 0);
    video.setAttribute("autoplay", "");
    video.volume = this.screen.volume;
    video.muted = !this.bool("audio", true);
    video.setAttribute("src", this.clip);
    this.iterations = 0;
    if (this.bool("scanlines", false) && !this.shaded) void this.shade();
    this.invalidate();
  }

  private async shade() {
    this.shaded = true;
    const entry = await window.Polymer.shaders.resolve("scanlines/scanline.slangp");
    if (!entry) return;
    const preset = await new ShaderPreset(entry.url).ready;
    try {
      this.video.attachShader(preset);
    } catch (error) {
      console.warn("longhorn: video scanlines", error);
    }
  }

  private fade() {
    if (this.frame.style.display === "") return;
    this.frame.style.display = "";
    const duration = this.number("fadeInTime", 1) * 1000, started = performance.now();
    const step = (now: number) => {
      const progress = duration > 0 ? Math.min(1, (now - started) / duration) : 1;
      this.video.style.opacity = String(progress);
      if (progress < 1) this.fading = requestAnimationFrame(step);
    };
    step(started);
  }

  private ended() {
    if (++this.iterations < this.number("iterationCount", 0)) return void this.video.play().catch(() => undefined);
    const done = this.string("onIterationsDone", "nothing");
    if (done === "nothing") return;
    this.frame.style.display = "none";
    if (done === "defaultImage") this.set("path", "");
  }

  private reset() {
    clearTimeout(this.timer);
    cancelAnimationFrame(this.fading);
    this.frame.style.display = "none";
    this.video.removeAttribute("src");
  }

  stop(restore: boolean) {
    this.reset();
    super.stop(restore);
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    const video = this.video;
    const { w, h } = this.box, [vw, vh] = [video.videoWidth, video.videoHeight];
    const max = this.pair("maxSize"), [, , pw, ph] = this.parentRect(), [ox, oy] = this.pair("origin") ?? [0, 0];
    const [aw, ah] = max ? [max[0] * pw, max[1] * ph] : [w, h];
    const scale = max && vw && vh ? Math.min(aw / vw, ah / vh) : 0;
    const [tx, ty] = this.pair("pillarboxThreshold") ?? [0.85, 0.9];
    const black = this.string("fadeInType", "black") === "black";
    const boxed = black && this.bool("pillarboxes", true) && (vw * scale <= aw * tx || vh * scale <= ah * ty);
    const [fw, fh] = scale && !boxed ? [vw * scale, vh * scale] : [aw, ah];
    const radius = this.number("videoCornerRadius", 0) * this.screen.width;
    Object.assign(this.frame.style, {
      left: `${ox * (w - fw)}px`, top: `${oy * (h - fh)}px`, width: `${fw}px`, height: `${fh}px`,
      borderRadius: radius ? `${radius}px` : "", backgroundColor: black ? "#000" : "",
    });
    const [cx, cy] = this.pair("cropPos") ?? [0.5, 0.5];
    Object.assign(video.style, { objectFit: this.pair("minSize") ? "cover" : max ? "contain" : "fill", objectPosition: `${cx * 100}% ${cy * 100}%` });
    video.setAttribute("data-corner-radius", String(radius));
    video.style.filter = this.filter();
  }
}

export class EsdeText extends TextComponent implements Updatable {
  private scroller: ReturnType<typeof setTimeout> | undefined;
  private labelObserver?: ResizeObserver;
  private offset = 0;
  private readonly marquee = new EsdeMarquee();

  static letterCase(text: string, mode: string) {
    if (mode === "uppercase") return text.toUpperCase();
    if (mode === "lowercase") return text.toLowerCase();
    if (mode === "capitalize") return text.replace(/(^|\s)(\S)/g, (_, space: string, letter: string) => space + letter.toUpperCase());
    return text;
  }

  applyTheme(element: ThemeElement) {
    super.applyTheme(element);
    const alignment = element.string("horizontalAlignment");
    if (alignment) this.set("alignment", alignment);
    if (!element.has("fontPath")) this.set("fontPath", ESDE_FONT);
    if (!element.has("fontSize")) this.set("fontSize", 0.045);
    if (!element.has("lineSpacing")) this.set("lineSpacing", 1.5);
  }

  protected content() {
    return EsdeText.letterCase(this.string("text"), this.string("letterCase"));
  }

  followLabel(label: EsdeText) {
    const start = label.pair("pos"), end = this.pair("pos");
    if (!start || !end || start[1] !== end[1] || start[0] >= end[0]) return;
    if ([this, label].some(item => item.pair("size")?.[0] || item.pair("origin")?.[0])) return;
    const gap = (end[0] - start[0]) * 100;
    this.labelObserver = new ResizeObserver(([entry]) => {
      this.node.style.marginLeft = `max(0px, ${entry.contentRect.width}px + 0.25em - ${gap}%)`;
    });
    this.labelObserver.observe(label.node);
  }

  private get container() {
    if (this.string("containerType") === "horizontal") return false;
    const container = this.state.get("container");
    return typeof container === "boolean" ? container : this.string("metadata") === "description";
  }

  protected changed(name: string) {
    if (name === "text" && this.container) this.restart();
  }

  private restart() {
    clearTimeout(this.scroller);
    this.offset = this.node.scrollTop = 0;
    this.scroller = setTimeout(this.scroll, this.number("containerStartDelay", 4.5) * 1000);
  }

  private scroll = () => {
    const end = this.node.scrollHeight - this.node.clientHeight;
    if (end <= 0) return;
    this.offset = Math.min(end, this.offset + this.fontSize() * 0.5 * this.number("containerScrollSpeed", 1) / 30);
    this.node.scrollTop = this.offset;
    this.scroller = this.offset >= end ? setTimeout(() => this.restart(), this.number("containerResetDelay", 7) * 1000) : setTimeout(this.scroll, 33);
  };

  stop(restore: boolean) {
    clearTimeout(this.scroller);
    this.labelObserver?.disconnect();
    this.marquee.stop();
    super.stop(restore);
  }

  protected singleLine() {
    const size = this.pair("size");
    if (!size) return true;
    if (size[1] === 0) return size[0] === 0;
    return size[1] * this.parentRect()[3] <= this.fontSize() * this.number("lineSpacing", 1.5);
  }

  protected fallback(value: string, missing: string) {
    if (value) return value;
    const fallback = this.string("defaultValue");
    return fallback === ":space:" ? " " : fallback || missing;
  }

  update(data: EsdeData) {
    const metadata = this.string("metadata"), systemdata = this.string("systemdata");
    if (metadata) {
      const value = EsdeMedia.metadata(EsdeMedia.game(data, this), data, metadata);
      this.set("text", this.fallback(value, ["developer", "publisher", "genre", "players"].includes(metadata) ? "unknown" : ""));
    } else if (systemdata) this.set("text", EsdeMedia.systemdata(data, systemdata));
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    if (this.container && !this.singleLine()) this.node.style.justifyContent = "flex-start";
    const margins = this.pair("backgroundMargins");
    const color = Color.css(this.number("backgroundColor", 0));
    this.node.style.boxShadow = margins ? `${-margins[0] * this.screen.width}px 0 0 ${color}, ${margins[1] * this.screen.width}px 0 0 ${color}` : "";
    const radius = this.number("backgroundCornerRadius", 0);
    this.node.style.borderRadius = radius ? `${radius * this.screen.width}px` : "";
    if (this.string("containerType") === "horizontal" && this.bool("container", false)) {
      this.marquee.show(this.node, this.node.textContent ?? "", this.number("containerScrollSpeed", 1), this.number("containerStartDelay", 1.5) * 1000, this.number("containerScrollGap", 1.5));
    }
  }
}

export class EsdeDateTime extends EsdeText {
  static format(date: Date, format: string) {
    const pad = (value: number) => String(value).padStart(2, "0");
    const tokens: Record<string, string> = {
      Y: String(date.getFullYear()), m: pad(date.getMonth() + 1), d: pad(date.getDate()),
      H: pad(date.getHours()), M: pad(date.getMinutes()), S: pad(date.getSeconds()),
    };
    return format.replace(/%([YmdHMS])/g, (_, token: string) => tokens[token]);
  }

  update(data: EsdeData) {
    const metadata = this.string("metadata", "releasedate"), game = EsdeMedia.game(data, this);
    const raw = metadata === "releasedate" || metadata === "lastplayed" ? String(game?.get(metadata) ?? "") : "";
    const match = /^(\d{4})(\d{2})(\d{2})(?:T(\d{2})(\d{2})(\d{2}))?/.exec(raw);
    const date = match && new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3]), Number(match[4] ?? 0), Number(match[5] ?? 0), Number(match[6] ?? 0));
    const value = !date ? "" : this.bool("displayRelative", false) ? DateTimeComponent.relative(date) : EsdeDateTime.format(date, this.string("format", "%Y-%m-%d"));
    this.set("text", this.fallback(value, metadata === "lastplayed" ? "never" : "unknown"));
  }
}

export class EsdeClock extends EsdeText {
  private timer: ReturnType<typeof setInterval> | undefined;

  applyTheme(element: ThemeElement) {
    super.applyTheme(element);
    if (!element.has("pos")) this.set("pos", [0.018, 0.016]);
    if (!element.has("fontSize")) this.set("fontSize", 0.035);
    if (!element.has("color")) this.set("color", 0xffffffff);
    this.tick();
    this.timer = setInterval(() => this.tick(), 10000);
  }

  private tick() {
    this.set("text", EsdeDateTime.format(new Date(), this.string("format", "%H:%M")));
  }

  update() {}

  stop(restore: boolean) {
    clearInterval(this.timer);
    super.stop(restore);
  }
}

export class EsdeGamelistInfo extends EsdeText {
  update(data: EsdeData) {
    this.set("text", String(data.count));
  }
}

export class EsdeRating extends Component implements Updatable {
  private layers = [document.createElement("div"), document.createElement("div")];

  applyTheme(element: ThemeElement) {
    super.applyTheme(element);
    if (!element.has("size")) this.set("size", [0, 0.06]);
    for (const layer of this.layers) {
      layer.style.cssText = "position:absolute;left:0;top:0;height:100%;display:flex;overflow:hidden";
      for (let star = 0; star < 5; star++) layer.appendChild(document.createElement("div"));
      this.node.appendChild(layer);
    }
  }

  update(data: EsdeData) {
    this.set("value", Number(EsdeMedia.game(data, this)?.get("rating") ?? 0));
  }

  private paths() {
    return [this.string("unfilledPath", "theme:///esde-resources/graphics/star_unfilled.svg"), this.string("filledPath", "theme:///esde-resources/graphics/star_filled.svg")].map(path => ThemeFiles.url(path));
  }

  protected measure(width: number | undefined, height: number | undefined, _parent: Rect): [number | undefined, number | undefined] {
    const url = this.paths()[0];
    const natural = ImageInfo.size(url);
    if (!natural) void ImageInfo.load(url).then(() => this.invalidate());
    const aspect = natural && natural[1] ? natural[0] / natural[1] : 1;
    const h = height || (width ?? 0) / (5 * aspect);
    return [h * aspect * 5, h];
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    const value = this.number("value", 0);
    if (value === 0 && this.bool("hideIfZero", false)) this.node.style.display = "none";
    const color = this.number("color", 0xffffffff), plain = Color.rgb(color) === 0xffffff;
    const paths = this.paths(), star = this.box.w / 5;
    this.layers.forEach((layer, index) => {
      layer.style.width = index ? `${value * 100}%` : "100%";
      layer.style.opacity = plain ? String(Color.alpha(color)) : "1";
      for (const icon of layer.children as HTMLCollectionOf<HTMLElement>) {
        const url = `url("${paths[index]}")`;
        Object.assign(icon.style, { flex: "none", width: `${star}px`, height: "100%", backgroundImage: plain ? url : "", backgroundSize: "100% 100%", backgroundColor: plain ? "" : Color.css(color) });
        icon.style.setProperty("mask-image", plain ? "none" : url);
        icon.style.setProperty("mask-size", "100% 100%");
      }
    });
  }
}

export class EsdeBadges extends Component implements Updatable {
  private badges: string[] = [];

  update(data: EsdeData) {
    const game = EsdeMedia.game(data, this);
    const active: Record<string, boolean> = { favorite: game?.get("favorite") === true, kidgame: game?.get("kidgame") === true, manual: game?.get("hasManual") === true };
    const slots = this.string("slots").split(/[\s,]+/).filter(Boolean);
    this.badges = (slots.includes("all") ? Object.keys(active) : slots).filter(slot => active[slot]);
    this.invalidate();
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    const style = this.node.style;
    const [mx, my] = this.pair("itemMargin") ?? [0.01, 0.01];
    style.display = this.badges.length ? "flex" : "none";
    style.flexDirection = this.string("direction", "row");
    style.flexWrap = "wrap";
    style.gap = `${my * this.screen.height}px ${mx * this.screen.width}px`;
    style.justifyContent = { center: "center", right: "flex-end" }[this.string("horizontalAlignment")] ?? "flex-start";
    const size = Math.min(this.box.h / Math.max(1, this.number("lines", 3)), this.box.w / Math.max(1, this.number("itemsPerLine", 4)));
    this.node.textContent = "";
    for (const badge of this.badges) {
      const icon = document.createElement("div");
      const path = this.string(`badge_${badge}`, `theme:///esde-resources/graphics/badge_${badge}.svg`);
      icon.style.cssText = `width:${size}px;height:${size}px;background:url("${ThemeFiles.url(path)}") center/contain no-repeat`;
      this.node.appendChild(icon);
    }
  }
}

const helpIcons: Readonly<Record<string, string>> = {
  "up/down": "dpad_updown", "left/right": "dpad_leftright", "up/down/left/right": "dpad_all", up: "dpad_up", down: "dpad_down",
  a: "button_a_XBOX", b: "button_b_XBOX", x: "button_x_XBOX", y: "button_y_XBOX", start: "button_start_XBOX", back: "button_back_XBOX",
  l: "button_l", r: "button_r", lr: "button_lr", lt: "button_lt", rt: "button_rt", ltrt: "button_ltrt", thumbstickclick: "thumbstick_click",
};

export class EsdeHelp extends Component implements Updatable {
  private prompts: readonly HelpPrompt[] = [];
  private rendered = "";

  applyTheme(element: ThemeElement) {
    super.applyTheme(element);
    if (!element.has("pos")) this.set("pos", [0.012, 0.9515]);
  }

  prompt(prompts: readonly HelpPrompt[]) {
    this.prompts = prompts;
    this.invalidate();
  }

  update() {}

  protected measure(): [number | undefined, number | undefined] {
    return [undefined, undefined];
  }

  private icon(button: string) {
    const name = helpIcons[button] ?? button;
    return ThemeFiles.url(this.string(`button_${name}`, `theme:///esde-resources/graphics/help/${name}.svg`));
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    const entries = this.string("entries", "all").split(/\s*,\s*/);
    const prompts = this.prompts.filter(([button]) => entries.includes("all") || entries.includes(button));
    const size = this.number("fontSize", 0.035) * Math.min(this.screen.width, this.screen.height);
    const scale = this.number("entryRelativeScale", 1);
    const [textSize, iconSize] = [size * Math.min(1, scale), size / Math.max(1, scale)];
    const style = this.node.style;
    style.display = this.bool("visible", true) && prompts.length ? "flex" : "none";
    style.alignItems = "center";
    style.whiteSpace = "nowrap";
    style.height = `${size}px`;
    style.fontFamily = `"${this.screen.font(this.string("fontPath") || ESDE_FONT)}"`;
    style.fontSize = `${textSize}px`;
    style.color = Color.css(this.number("textColor", 0x777777ff));
    const iconColor = Color.css(this.number("iconColor", 0x777777ff));
    const spacing = this.number("entrySpacing", 0.00833) * this.screen.width, gap = this.number("iconTextSpacing", 0.00416) * this.screen.width;
    const key = JSON.stringify([prompts, size, iconColor, spacing, gap, this.string("letterCase")]);
    if (this.rendered === key) return;
    this.rendered = key;
    this.node.textContent = "";
    this.node.append(...prompts.flatMap(([button, label], index) => {
      const icon = document.createElement("span");
      icon.style.cssText = `display:inline-block;width:${iconSize}px;height:${iconSize}px;margin:0 ${gap}px 0 ${index ? spacing : 0}px;background-color:${iconColor}`;
      icon.style.setProperty("mask-image", `url("${this.icon(button)}")`);
      icon.style.setProperty("mask-size", "contain");
      icon.style.setProperty("mask-repeat", "no-repeat");
      icon.style.setProperty("mask-position", "center");
      const text = document.createElement("span");
      text.textContent = EsdeText.letterCase(label, this.string("letterCase", "uppercase"));
      return [icon, text];
    }));
  }
}
