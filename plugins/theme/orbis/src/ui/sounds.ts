import { createSignal } from "solid-js";
import { NavigationController, useNavigation, type ActionName, type InputAction } from "@polymer-fe/solid/navigation";
import cancel from "../assets/sounds/cancel.wav";
import close from "../assets/sounds/close.wav";
import decide from "../assets/sounds/decide.wav";
import dialog from "../assets/sounds/dialog.wav";
import edit from "../assets/sounds/edit.wav";
import launch from "../assets/sounds/launch.wav";
import move from "../assets/sounds/move.wav";
import open from "../assets/sounds/open.wav";
import page from "../assets/sounds/page.wav";
import settle from "../assets/sounds/settle.wav";

const SOURCES = { cancel, close, decide, dialog, edit, launch, move, open, page, settle };
export type SoundName = keyof typeof SOURCES;

const VOICES = 3;
const MUSIC_KEY = "polymer.orbis.music";
const TRACK = "livearea.ogg";
const PRESSES: Partial<Record<ActionName, SoundName>> = { move: "move", activate: "decide", back: "cancel", details: "decide", option: "decide", pause: "decide", previous: "decide", next: "decide", confirm: "decide" };

/** Interface sounds, played through pooled audio elements so rapid repeats overlap. */
export class SoundBoard {
  private readonly music = createSignal(false);
  private readonly track = createSignal<string>();
  readonly musicUrl = (theme?: string) => this.music[0]() ? theme ?? this.track[0]() : undefined;

  async restoreMusic() {
    const storage = await navigator.storage.getDirectory();
    if (await storage.getFileHandle(TRACK).catch(() => null)) this.track[1](`theme-data:///${TRACK}`);
    this.music[1](await localStorage.getItem(MUSIC_KEY) !== "off");
  }

  async setMusic(enabled: boolean, theme?: string) {
    if (enabled && !theme && !this.track[0]()) {
      const [picked] = await showOpenFilePicker({ types: [{ description: "Background music", accept: { "audio/*": [".ogg", ".mp3", ".flac", ".wav"] } }] })
        .catch(error => { if (error?.name === "AbortError") return []; throw error; });
      if (!picked) return;
      const storage = await navigator.storage.getDirectory();
      const writable = await (await storage.getFileHandle(TRACK, { create: true })).createWritable();
      await writable.write(await (await picked.getFile()).arrayBuffer());
      await writable.close();
      this.track[1](`theme-data:///${TRACK}`);
    }
    this.music[1](enabled);
    await localStorage.setItem(MUSIC_KEY, enabled ? "on" : "off");
  }

  private readonly voices = new Map<SoundName, { elements: HTMLAudioElement[]; next: number }>();
  played = false;

  mount(parent: HTMLElement) {
    const host = document.createElement("div");
    host.hidden = true;
    for (const [name, src] of Object.entries(SOURCES) as [SoundName, string][]) {
      const elements = Array.from({ length: VOICES }, () => {
        const element = document.createElement("audio");
        element.preload = "auto";
        element.src = src;
        host.append(element);
        return element;
      });
      this.voices.set(name, { elements, next: 0 });
    }
    parent.append(host);
    return () => { host.remove(); this.voices.clear(); };
  }

  play(name: SoundName) {
    this.played = true;
    const voice = this.voices.get(name);
    if (!voice) return;
    const element = voice.elements[voice.next++ % voice.elements.length];
    element.currentTime = 0;
    void element.play().catch(() => {});
  }
}

export class OrbisNavigation extends NavigationController {
  readonly sounds = new SoundBoard();

  override dispatch(action: InputAction) {
    const editing = action.origin === "keyboard" && !!document.activeElement?.closest("input, textarea, [contenteditable='true']");
    this.sounds.played = editing;
    const routed = super.dispatch(action);
    const press = PRESSES[action.type];
    if (!this.sounds.played && action.event.defaultPrevented && press) this.sounds.play(press);
    return routed;
  }

  override attach(target: Document) {
    const detach = super.attach(target);
    const unmount = this.sounds.mount(target.body);
    return () => { unmount(); detach(); };
  }
}

export const useSounds = () => useNavigation<OrbisNavigation>().sounds;
