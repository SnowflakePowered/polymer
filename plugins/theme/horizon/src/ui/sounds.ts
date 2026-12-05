import move from "../assets/sounds/move.wav";
import select from "../assets/sounds/select.wav";
import back from "../assets/sounds/back.wav";
import blocked from "../assets/sounds/blocked.wav";
import launch from "../assets/sounds/launch.wav";
import type { ActionName } from "@polymer-fe/frontend/navigation";

export type SoundName = "move" | "select" | "back" | "blocked" | "launch";

const SOURCES: Record<SoundName, string> = { move, select, back, blocked, launch };
const VOICES = 3;
const HANDLED: Partial<Record<ActionName, SoundName>> = { move: "move", activate: "select", back: "back", details: "select", previous: "move", next: "move" };

/** Plays the shell's UI sounds through pooled, connected audio elements so rapid repeats overlap. */
export class SoundBoard {
  private readonly voices = new Map<SoundName, { elements: HTMLAudioElement[]; next: number }>();
  private host: HTMLElement | null = null;
  played = false;

  mount(parent: HTMLElement) {
    this.host = document.createElement("div");
    this.host.hidden = true;
    for (const [name, src] of Object.entries(SOURCES) as [SoundName, string][]) {
      const elements = Array.from({ length: VOICES }, () => {
        const element = document.createElement("audio");
        element.preload = "auto";
        element.src = src;
        this.host!.append(element);
        return element;
      });
      this.voices.set(name, { elements, next: 0 });
    }
    parent.append(this.host);
    return () => { this.host?.remove(); this.host = null; this.voices.clear(); };
  }

  play(name: SoundName) {
    this.played = true;
    const voice = this.voices.get(name);
    if (!voice) return;
    const element = voice.elements[voice.next++ % voice.elements.length];
    element.currentTime = 0;
    void element.play().catch(() => {});
  }

  /** Sounds an action the shell routed, unless a handler already chose one. */
  routed(type: ActionName, handled: boolean) {
    if (this.played) return;
    const name = handled ? HANDLED[type] : type === "move" ? "blocked" : undefined;
    if (name) this.play(name);
  }
}
