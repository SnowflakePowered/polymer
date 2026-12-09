import { ThemeFiles } from "../theme/files";
import type { ThemeElement } from "../theme/model";
import { Component, type Screen } from "./component";
import { ImageComponent } from "./image";
import { CarouselComponent, ImageGridComponent, TextListComponent } from "./lists";
import { HelpComponent } from "./help";
import { DateTimeComponent, NinePatchComponent, RatingComponent, RectangleComponent, StackPanelComponent, VideoComponent } from "./shapes";
import { TextComponent } from "./text";

type ComponentClass = new (screen: Screen, type: string, name: string) => Component;

const classes: Readonly<Record<string, ComponentClass>> = {
  image: ImageComponent, text: TextComponent, textlist: TextListComponent, carousel: CarouselComponent,
  gamecarousel: CarouselComponent, rectangle: RectangleComponent, ninepatch: NinePatchComponent,
  rating: RatingComponent, datetime: DateTimeComponent, video: VideoComponent, clock: TextComponent,
  imagegrid: ImageGridComponent, helpsystem: HelpComponent, stackpanel: StackPanelComponent, webimage: ImageComponent,
};

export class ThemeScreen implements Screen {
  readonly width: number;
  readonly height: number;
  private fonts = new Map<string, string>();
  private sounds = new Map<string, HTMLAudioElement>();
  private speakers: HTMLElement;
  private level = 1;

  constructor(readonly root: HTMLElement) {
    this.width = window.innerWidth || 1920;
    this.height = window.innerHeight || 1080;
    root.style.cssText = `position:absolute;left:0;top:0;width:${this.width}px;height:${this.height}px;overflow:hidden;background:#000`;
    this.speakers = document.createElement("div");
    this.speakers.hidden = true;
    document.body.appendChild(this.speakers);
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
    family = `es-font-${this.fonts.size}`;
    this.fonts.set(path, family);
    const style = document.createElement("style");
    style.textContent = `@font-face { font-family: "${family}"; src: url("${ThemeFiles.url(path)}"); }`;
    document.head.appendChild(style);
    return family;
  }
}
