import type { MenuCue, ShellScreen } from "@polymer-fe/theme-shell/menu";
import type { Preferences } from "./preferences";
import type { Cocoon } from "./theme";

const effects = import.meta.glob<string>("./sounds/*.ogg", { eager: true, import: "default", query: "?url&no-inline" });
const cues: Record<MenuCue, string> = {
  navigate: "navigate", select: "select", back: "back", menu: "start_modal_open", pause: "context_menu",
  resume: "game_resume", suspend: "game_suspend", quit: "end_session", increase: "slider_increase",
  decrease: "slider_decrease", enable: "toggle_on", disable: "toggle_off", key: "flutterkey_key",
  delete: "flutterkey_delete", submit: "flutterkey_enter",
};
const fallback: Record<string, string> = {
  folder_close: "back", log_scroll_tick: "navigate", launch: "game_launch", error: "notification",
};
const formats = ["ogg", "wav", "mp3", "m4a", "flac"];

export class Screen implements ShellScreen {
  private host = document.createElement("div");
  private voices = new Map<string, HTMLAudioElement[]>();
  private level = 1;
  private theme?: Cocoon;
  private pending?: string;
  private music?: HTMLAudioElement;
  private tracks: string[] = [];
  private track = 0;
  private suspended = false;
  private focused = true;
  private musicLevel = 0;

  constructor(parent: HTMLElement, private preferences: Preferences) {
    this.host.hidden = true;
    parent.append(this.host);
    const onFocus = (event: Event) => {
      if (event.target !== window) return;
      this.focused = event.type === "focus";
      this.background(this.suspended, this.musicLevel);
    };
    window.addEventListener("blur", onFocus);
    window.addEventListener("focus", onFocus);
  }

  get width() { return window.innerWidth; }
  get height() { return window.innerHeight; }
  font() { return "Nunito"; }

  get volume() { return this.level; }
  set volume(value: number) {
    this.level = value;
    for (const group of this.voices.values()) {
      for (const voice of group) voice.volume = this.gain;
    }
  }

  private get gain() {
    return this.level * (this.theme?.number("sfx_volume", 1) ?? 1);
  }

  get playing() {
    const music = this.music;
    if (!music || music.paused || !music.readyState) return "";
    const seconds = Math.floor(music.currentTime);
    const name = decodeURIComponent(this.tracks[this.track].split("/").at(-1)!).replace(/\.[^.]+$/, "");
    return name + "  ·  " + Math.floor(seconds / 60) + ":" + String(seconds % 60).padStart(2, "0");
  }

  background(suspended: boolean, level: number) {
    this.suspended = suspended;
    this.musicLevel = level;
    const music = this.music;
    if (!music) return;
    music.volume = level * (this.theme?.number("music_volume", 1) ?? 1);
    if (!this.focused || suspended || !music.volume) music.pause();
    else if (music.paused) void music.play().catch(error => console.warn("silk: music", error));
  }

  load(theme: Cocoon) {
    this.music?.pause();
    this.music = undefined;
    this.theme = theme;
    this.voices.clear();
    this.host.replaceChildren();
    this.tracks = theme.music();
    this.track = 0;
    if (this.tracks.length) {
      const music = this.music = document.createElement("audio");
      if (this.tracks.length === 1) music.setAttribute("loop", "");
      music.addEventListener("error", () => console.warn("silk: unable to play music", music.currentSrc));
      music.setAttribute("src", this.tracks[0]);
      music.addEventListener("ended", () => {
        if (music !== this.music) return;
        this.track = (this.track + 1) % this.tracks.length;
        music.setAttribute("src", this.tracks[this.track]);
        this.background(this.suspended, this.musicLevel);
      });
      this.host.append(music);
      this.background(this.suspended, this.musicLevel);
    }
    for (const name of ["navigate", "select", "back", "folder_open", "log_scroll_tick", "open_edit"]) this.pool(name);
  }

  private pool(name: string) {
    const key = fallback[name] ?? name;
    const url = this.theme?.asset("sounds/" + name, formats)
      ?? (key !== name ? this.theme?.asset("sounds/" + key, formats) : undefined)
      ?? effects["./sounds/" + name + ".ogg"] ?? effects["./sounds/" + key + ".ogg"];
    if (!url) return;
    const existing = this.voices.get(url);
    if (existing) return existing;
    const group = Array.from({ length: ["navigate", "log_scroll_tick", "flutterkey_key", "silk_carousel_move"].includes(name) ? 3 : 1 }, () => {
      const audio = document.createElement("audio");
      audio.preload = "auto";
      audio.setAttribute("src", url);
      audio.volume = this.gain;
      this.host.append(audio);
      return audio;
    });
    this.voices.set(url, group);
    return group;
  }

  feedback(cue: MenuCue) {
    this.play(cues[cue]);
  }

  play(name: string) {
    if (this.focused && this.preferences.navigationHaptics &&
        ["navigate", "log_scroll_tick", "page_change", "silk_carousel_move", "increase", "decrease", "enable", "disable"].includes(name)) {
      navigator.vibrate?.(10);
    }
    if (!this.pending) queueMicrotask(() => {
      const cue = this.pending!;
      this.pending = undefined;
      if (!this.gain) return;
      const voices = this.pool(cue);
      if (!voices) return;
      const audio = voices.shift()!;
      voices.push(audio);
      audio.currentTime = 0;
      void audio.play().catch(error => console.warn("silk: sound", cue, error));
    });
    this.pending = name;
  }
}
