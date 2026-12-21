import { QObject } from "../engine/object";
import { Item } from "./item";

const FITS = ["fill", "contain", "cover"];
const MEDIA = {
  source: { type: "url" }, autoPlay: { type: "bool" }, loops: { type: "int", value: 1 }, muted: { type: "bool" }, volume: { type: "real", value: 1 },
  playbackState: { type: "int" }, position: { type: "int" }, duration: { type: "int" }, status: { type: "int" }, seekable: { type: "bool" },
  playbackRate: { type: "real", value: 1 }, playlist: { type: "var", value: null }, hasAudio: { type: "bool" }, hasVideo: { type: "bool" }, autoLoad: { type: "bool", value: true },
  audioRole: { type: "int" }, notifyInterval: { type: "int", value: 1000 },
} as const;
const STATES = { StoppedState: 0, PlayingState: 1, PausedState: 2, Infinite: -1, NoMedia: 0, Loading: 1, Loaded: 2, Buffering: 4, Stalled: 3, Buffered: 5, EndOfMedia: 6, InvalidMedia: 7, UnknownStatus: 8 };

/** Plays one media element for `Video`, `Audio` and `MediaPlayer`, mirroring its state into QtMultimedia properties. */
class MediaElement {
  constructor(private owner: QObject, readonly element: HTMLMediaElement) {
    element.addEventListener("loadedmetadata", () => this.owner.property("duration")!.store(Math.round(element.duration * 1000) || 0));
    element.addEventListener("timeupdate", () => this.owner.property("position")!.store(Math.round(element.currentTime * 1000)));
    element.addEventListener("ended", () => this.ended());
    element.addEventListener("error", () => this.owner.property("status")!.store(7));
  }

  private ended() {
    const loops = this.owner.property("loops")!.peek() as number, playlist = this.owner.property("playlist")!.peek();
    if (playlist instanceof Playlist && playlist.property("itemCount")!.peek()) {
      playlist.next();
      return this.element.getAttribute("src") ? this.restart() : this.finish();
    }
    if (loops < 0 || loops > 1) {
      this.element.currentTime = 0;
      void this.element.play().catch(() => {});
      return;
    }
    this.finish();
  }

  private restart() {
    this.element.currentTime = 0;
    void this.element.play().catch(() => {});
  }

  private finish() {
    this.owner.property("playbackState")!.store(0);
    this.owner.property("status")!.store(6);
    this.owner.signal("stopped")?.emit();
  }

  changed(name: string) {
    const value = this.owner.property(name)!.peek();
    if (name === "source") this.load(String(value ?? ""));
    else if (name === "playlist" && value instanceof Playlist) this.owner.property("source")!.bind(() => value.property("currentItemSource")!.get(), "playlist");
    else if (name === "muted") this.element.muted = !!value;
    else if (name === "volume") this.element.volume = Math.max(0, Math.min(1, Number(value)));
    else if (name === "playbackRate") this.element.playbackRate = Number(value) || 1;
  }

  private load(source: string) {
    this.stop();
    if (source) this.element.setAttribute("src", source);
    else this.element.removeAttribute("src");
    this.owner.property("status")!.store(source ? 1 : 0);
    if (source && this.owner.property("autoPlay")!.peek()) this.play();
  }

  play() {
    if (!this.element.getAttribute("src")) return;
    this.owner.property("playbackState")!.store(1);
    this.owner.signal("playing")?.emit();
    void this.element.play().catch(() => {});
  }

  pause() {
    this.element.pause();
    this.owner.property("playbackState")!.store(2);
    this.owner.signal("paused")?.emit();
  }

  stop() {
    this.element.pause();
    if (this.element.getAttribute("src")) this.element.currentTime = 0;
    this.owner.property("playbackState")!.store(0);
  }

  seek(position: number) {
    this.element.currentTime = position / 1000;
  }

  complete() {
    if (this.owner.property("autoPlay")!.peek()) this.play();
  }
}

/** QtMultimedia `Playlist`: an ordered list of sources a player steps through. */
export class Playlist extends QObject {
  static override readonly properties: typeof QObject.properties = { playbackMode: { type: "int" }, currentIndex: { type: "int", value: -1 }, itemCount: { type: "int" }, currentItemSource: { type: "url" } };
  static override readonly methods: typeof QObject.methods = ["addItem", "clear", "next", "previous", "itemSource", "shuffle", "removeItem", "insertItem"];
  static override readonly enums: typeof QObject.enums = { CurrentItemOnce: 0, CurrentItemInLoop: 1, Sequential: 2, Loop: 3, Random: 4 };
  private sources: string[] = [];
  private items: PlaylistItem[] = [];

  override adopt(child: QObject) {
    if (child instanceof PlaylistItem) this.items.push(child);
    this.own(child);
  }

  override componentComplete() {
    super.componentComplete();
    for (const item of this.items) this.sources.push(String(item.property("source")!.peek()));
    if (this.items.length) this.update(Math.max(0, this.property("currentIndex")!.peek() as number));
  }

  private update(index: number) {
    this.property("itemCount")!.store(this.sources.length);
    this.property("currentIndex")!.store(index);
    this.property("currentItemSource")!.store(this.sources[index] ?? "");
  }

  addItem(source: string) {
    this.sources.push(String(source));
    this.update(Math.max(0, this.property("currentIndex")!.peek() as number));
    return true;
  }

  insertItem(index: number, source: string) {
    this.sources.splice(index, 0, String(source));
    this.update(Math.max(0, this.property("currentIndex")!.peek() as number));
    return true;
  }

  removeItem(index: number) {
    this.sources.splice(index, 1);
    this.update(Math.min(this.property("currentIndex")!.peek() as number, this.sources.length - 1));
    return true;
  }

  clear() {
    this.sources = [];
    this.update(-1);
    return true;
  }

  itemSource(index: number) {
    return this.sources[index] ?? "";
  }

  next() {
    const count = this.sources.length, index = (this.property("currentIndex")!.peek() as number) + 1;
    const mode = this.property("playbackMode")!.peek() as number;
    this.update(mode === 1 ? index - 1 : mode === 3 ? index % Math.max(1, count) : mode === 4 ? Math.floor(Math.random() * count) : index < count ? index : -1);
  }

  previous() {
    const count = this.sources.length, index = (this.property("currentIndex")!.peek() as number) - 1;
    this.update(index < 0 ? (this.property("playbackMode")!.peek() === 3 ? count - 1 : -1) : index);
  }

  shuffle() {
    this.sources.sort(() => Math.random() - 0.5);
    this.update(this.sources.length ? 0 : -1);
  }
}
QObject.install(Playlist);

/** A `PlaylistItem` declared inside a `Playlist`. */
export class PlaylistItem extends QObject {
  static override readonly properties: typeof QObject.properties = { source: { type: "url" } };
}
QObject.install(PlaylistItem);

/** QtMultimedia `Video`: a `<video>` element filling the item. */
export class Video extends Item {
  static override readonly properties: typeof QObject.properties = { ...MEDIA, fillMode: { type: "int", value: 1 } };
  static override readonly signals: typeof QObject.signals = { playing: [], paused: [], stopped: [] };
  static override readonly methods: typeof QObject.methods = ["play", "pause", "stop", "seek"];
  static override readonly enums: typeof QObject.enums = STATES;
  private media: MediaElement;

  constructor() {
    super();
    const video = document.createElement("video");
    video.style.cssText = "position:absolute;left:0;top:0;width:100%;height:100%";
    this.node.appendChild(video);
    this.media = new MediaElement(this, video);
  }

  override changed(name: string) {
    super.changed(name);
    if (this.media) this.media.changed(name);
  }

  protected override paint() {
    super.paint();
    this.media.element.style.setProperty("object-fit", FITS[this.read<number>("fillMode")] ?? "contain");
  }

  play() { this.media.play(); }
  pause() { this.media.pause(); }
  stop() { this.media.stop(); }
  seek(position: number) { this.media.seek(position); }

  override componentComplete() {
    super.componentComplete();
    this.media.complete();
  }

  override destroy() {
    this.media.stop();
    super.destroy();
  }
}
QObject.install(Video);

/** QtMultimedia `Audio`/`MediaPlayer`: an `<audio>` element with no visual. */
export class MediaPlayer extends QObject {
  static override readonly properties: typeof QObject.properties = MEDIA;
  static override readonly signals: typeof QObject.signals = { playing: [], paused: [], stopped: [] };
  static override readonly methods: typeof QObject.methods = ["play", "pause", "stop", "seek"];
  static override readonly enums: typeof QObject.enums = STATES;
  private media: MediaElement;

  constructor() {
    super();
    this.media = new MediaElement(this, document.createElement("audio"));
  }

  override changed(name: string) {
    super.changed(name);
    if (this.media) this.media.changed(name);
  }

  play() { this.media.play(); }
  pause() { this.media.pause(); }
  stop() { this.media.stop(); }
  seek(position: number) { this.media.seek(position); }

  override componentComplete() {
    super.componentComplete();
    this.media.complete();
  }

  override destroy() {
    this.media.stop();
    super.destroy();
  }
}
QObject.install(MediaPlayer);

/** QtMultimedia `SoundEffect`: a short sound restarted on every `play()`. */
export class SoundEffect extends QObject {
  static override readonly properties: typeof QObject.properties = { source: { type: "url" }, volume: { type: "real", value: 1 }, muted: { type: "bool" }, loops: { type: "int", value: 1 }, playing: { type: "bool" }, status: { type: "int" } };
  static override readonly methods: typeof QObject.methods = ["play", "stop"];
  static override readonly enums: typeof QObject.enums = { Infinite: -2, Null: 0, Loading: 1, Ready: 2, Error: 3 };
  private audio = document.createElement("audio");

  override changed(name: string) {
    super.changed(name);
    if (name === "source") this.audio.setAttribute("src", String(this.property("source")!.peek() ?? ""));
  }

  play() {
    this.audio.volume = this.property("muted")!.peek() ? 0 : Math.max(0, Math.min(1, this.property("volume")!.peek() as number));
    this.audio.currentTime = 0;
    void this.audio.play().catch(() => {});
  }

  stop() {
    this.audio.pause();
  }
}
QObject.install(SoundEffect);

export class VideoOutput extends Item {
  static override readonly properties: typeof QObject.properties = { fillMode: { type: "int", value: 1 }, source: { type: "var", value: null } };
  static override readonly enums: typeof QObject.enums = { Stretch: 0, PreserveAspectFit: 1, PreserveAspectCrop: 2 };
}
QObject.install(VideoOutput);
