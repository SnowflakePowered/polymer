import type { MenuCue, ShellScreen } from "@polymer-fe/theme-shell/menu";
import type { Cocoon } from "./theme";

const effects = import.meta.glob<string>("./sounds/*.ogg", { eager: true, import: "default", query: "?url&no-inline" });
const cues: Record<MenuCue, string> = {
  navigate: "navigate", select: "select", back: "back", menu: "start_modal_open", pause: "context_menu",
  resume: "game_resume", suspend: "game_suspend", quit: "end_session", increase: "slider_increase",
  decrease: "slider_decrease", enable: "toggle_on", disable: "toggle_off", key: "flutterkey_key",
  delete: "flutterkey_delete", submit: "flutterkey_enter",
};
const fallback: Record<string, string> = {
  folder_close: "back", launch: "game_launch", error: "notification",
};
const formats = ["ogg", "wav", "mp3", "m4a", "flac"];

export class Screen implements ShellScreen {
  private host = document.createElement("div");
  private voices = new Map<string, HTMLAudioElement[]>();
  private level = 1;
  private theme?: Cocoon;
  private pending?: string;

  constructor(parent: HTMLElement) {
    this.host.hidden = true;
    parent.append(this.host);
  }

  get width() { return window.innerWidth; }
  get height() { return window.innerHeight; }
  font() { return "Roboto"; }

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

  load(theme: Cocoon) {
    this.theme = theme;
    this.voices.clear();
    this.host.replaceChildren();
    for (const name of ["navigate", "select", "back", "folder_open"]) this.pool(name);
  }

  private pool(name: string) {
    const key = fallback[name] ?? name;
    const url = this.theme?.asset("sounds/" + name, formats)
      ?? (key !== name ? this.theme?.asset("sounds/" + key, formats) : undefined)
      ?? effects["./sounds/" + key + ".ogg"];
    if (!url) return;
    const existing = this.voices.get(url);
    if (existing) return existing;
    const group = Array.from({ length: name === "navigate" || name === "flutterkey_key" ? 3 : 1 }, () => {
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
