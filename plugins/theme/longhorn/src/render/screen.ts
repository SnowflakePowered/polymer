import { ImageGridComponent } from "./grid";
import { ThemeFiles } from "../theme/files";
import type { ThemeElement } from "../theme/model";
import { Component, type Screen } from "./component";
import { ImageComponent } from "./image";
import { CarouselComponent, TextListComponent } from "./lists";
import { HelpComponent } from "./help";
import { DateTimeComponent, NinePatchComponent, RatingComponent, RectangleComponent, StackPanelComponent } from "./shapes";
import { ScreenShader } from "./layers";
import { VideoComponent } from "./video";
import { EsdeClock } from "../esde/render/elements";
import { BatteryIconComponent, BatteryIndicatorComponent, BatteryTextComponent, NetworkIconComponent } from "./status";
import { TextComponent } from "./text";

type ComponentClass = new (screen: Screen, type: string, name: string) => Component;

const classes: Readonly<Record<string, ComponentClass>> = {
  screenshader: ScreenShader, image: ImageComponent, text: TextComponent, textlist: TextListComponent, carousel: CarouselComponent,
  gamecarousel: CarouselComponent, rectangle: RectangleComponent, ninepatch: NinePatchComponent,
  rating: RatingComponent, datetime: DateTimeComponent, video: VideoComponent, clock: EsdeClock,
  imagegrid: ImageGridComponent, helpsystem: HelpComponent, stackpanel: StackPanelComponent, webimage: ImageComponent,
  networkIcon: NetworkIconComponent, batteryIcon: BatteryIconComponent, batteryText: BatteryTextComponent,
  batteryIndicator: BatteryIndicatorComponent,
};

export class ThemeScreen implements Screen {
  width = 0;
  height = 0;
  private fonts = new Map<string, string>();
  private faces = document.createElement("style");
  private faceCount = 0;
  private sounds = new Map<string, HTMLAudioElement>();
  private speakers: HTMLElement;
  private level = 1;

  constructor(readonly root: HTMLElement) {
    this.resize();
    this.speakers = document.createElement("div");
    this.speakers.hidden = true;
    document.body.appendChild(this.speakers);
    document.head.appendChild(this.faces);
  }

  clear(...keep: Node[]) {
    this.root.replaceChildren(...keep);
    this.speakers.replaceChildren();
    this.sounds.clear();
    this.faces.textContent = "";
    this.fonts.clear();
  }

  resize() {
    const width = window.innerWidth || 1920, height = window.innerHeight || 1080;
    if (width === this.width && height === this.height) return false;
    [this.width, this.height] = [width, height];
    this.root.style.cssText = `position:absolute;left:0;top:0;width:${width}px;height:${height}px;overflow:hidden;background:#000`;
    return true;
  }

  get volume() {
    return this.level;
  }

  set volume(value: number) {
    this.level = value;
    for (const media of [...this.sounds.values(), ...this.root.querySelectorAll("video")]) media.volume = value;
  }

  play(path: string) {
    let sound = this.sounds.get(path);
    if (!sound) {
      sound = document.createElement("audio");
      sound.preload = "auto";
      sound.src = ThemeFiles.url(path);
      this.speakers.appendChild(sound);
      this.sounds.set(path, sound);
    }
    sound.currentTime = 0;
    sound.volume = this.level;
    void sound.play().catch(() => {});
  }

  create(name: string, element: ThemeElement) {
    const Class = classes[element.type] ?? Component;
    const component = new Class(this, element.type, name);
    component.applyTheme(element);
    return component;
  }

  font(path: string) {
    let family = this.fonts.get(path);
    if (family) return family;
    family = `es-font-${this.faceCount++}`;
    this.fonts.set(path, family);
    this.faces.textContent += `@font-face { font-family: "${family}"; src: url("${ThemeFiles.url(path)}"); }\n`;
    return family;
  }
}
