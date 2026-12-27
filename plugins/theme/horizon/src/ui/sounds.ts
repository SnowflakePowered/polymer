import move from "../assets/sounds/move.wav";
import select from "../assets/sounds/select.wav";
import back from "../assets/sounds/back.wav";
import blocked from "../assets/sounds/blocked.wav";
import launch from "../assets/sounds/launch.wav";
import type { ActionName } from "@polymer-fe/frontend/navigation";

const effects = import.meta.glob<string>("../assets/qlaunch/*.wav", { eager: true, import: "default" });
const SOURCES = {
  move: effects["../assets/qlaunch/SeBtnFocus.wav"] ?? move,
  select: effects["../assets/qlaunch/SeBtnDecide.wav"] ?? select,
  back: effects["../assets/qlaunch/SeFooterDecideBack.wav"] ?? back,
  blocked: effects["../assets/qlaunch/SeKeyErrorCursor.wav"] ?? blocked,
  launch: effects["../assets/qlaunch/SeGameIconDecide.wav"] ?? launch,
  category: effects["../assets/qlaunch/SeSetNaviFocus.wav"] ?? move,
  dock: effects["../assets/qlaunch/SeAppletGrayBtnFocus.wav"] ?? move,
  tile: effects["../assets/qlaunch/SeGameIconFocus.wav"] ?? move,
  tileLimit: effects["../assets/qlaunch/SeGameIconLimit.wav"] ?? blocked,
  toggleOn: effects["../assets/qlaunch/SeToggleBtnOn.wav"] ?? select,
  toggleOff: effects["../assets/qlaunch/SeToggleBtnOff.wav"] ?? select,
};
export type SoundName = keyof typeof SOURCES;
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
    if (name === "move") {
      const active = document.activeElement;
      if (active?.closest(".hz-categories")) name = "category";
      else if (active?.closest(".horizon-home-dock")) name = "dock";
      else if (active?.closest(".horizon-home-track, .horizon-game-wall")) name = "tile";
    }
    if (name === "blocked" && document.activeElement?.closest(".horizon-home-track, .horizon-game-wall")) name = "tileLimit";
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
