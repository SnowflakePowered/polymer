import { For } from "solid-js";
import move from "../assets/sounds/deck_ui_navigation.wav";
import select from "../assets/sounds/deck_ui_default_activation.wav";
import back from "../assets/sounds/deck_ui_hide_modal.wav";
import blocked from "../assets/sounds/deck_ui_bumper_end_02.wav";
import launch from "../assets/sounds/deck_ui_launch_game.wav";

const sources = { move, select, back, blocked, launch };
export type SoundName = keyof typeof sources;

export class SoundBoard {
  private readonly elements = new Map<SoundName, HTMLAudioElement>();

  play(name: SoundName) {
    const launching = this.elements.get("launch");
    if (name !== "launch" && launching && !launching.paused && !launching.ended) return;
    const element = this.elements.get(name);
    if (!element) return;
    element.currentTime = 0;
    void element.play().catch(() => {});
  }

  readonly Players = () => <For each={Object.entries(sources) as [SoundName, string][]}>{([name, src]) =>
    <audio hidden preload="auto" src={src} ref={element => this.elements.set(name, element)} />
  }</For>;
}
