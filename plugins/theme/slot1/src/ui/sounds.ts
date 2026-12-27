import { NavigationController, useNavigation, type ActionName, type InputAction } from "@polymer-fe/solid/navigation";
import click from "../assets/sounds/click.wav";
import open from "../assets/sounds/open.wav";
import scroll from "../assets/sounds/scroll.wav";

export type SoundName = "click" | "open" | "scroll";

const SOURCES: Record<SoundName, string> = { click, open, scroll };
const VOICES = 3;
const PRESSES: ReadonlySet<ActionName> = new Set(["move", "activate", "back", "details", "option", "pause", "previous", "next", "confirm"]);

/** Socket's interface sounds, played through pooled audio elements so rapid repeats overlap. */
export class SoundBoard {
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

export class Slot1Navigation extends NavigationController {
  readonly sounds = new SoundBoard();

  /** The right stick turns the cart on screen, so it never navigates. */
  override dispatch(action: InputAction) {
    if (action.stick === "right") return false;
    const editing = action.origin === "keyboard" && !!document.activeElement?.closest("input, textarea, [contenteditable='true']");
    this.sounds.played = editing;
    const routed = super.dispatch(action);
    if (!this.sounds.played && action.event.defaultPrevented && PRESSES.has(action.type)) this.sounds.play("click");
    return routed;
  }

  override attach(target: Document) {
    const detach = super.attach(target);
    const unmount = this.sounds.mount(target.body);
    return () => { unmount(); detach(); };
  }
}

export const useSounds = () => useNavigation<Slot1Navigation>().sounds;
