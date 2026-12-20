import type { ShellScreen } from "@polymer-fe/theme-shell/menu";

/** Fonts and interface sounds for the shell's menus. */
export class SleipnirScreen implements ShellScreen {
  private fonts = new Map<string, string>();
  private faces = document.head.appendChild(document.createElement("style"));
  private sounds = new Map<string, HTMLAudioElement>();
  private level = 1;

  get width() {
    return window.innerWidth;
  }

  get height() {
    return window.innerHeight;
  }

  get volume() {
    return this.level;
  }

  set volume(value: number) {
    this.level = value;
    for (const sound of this.sounds.values()) sound.volume = value;
  }

  font(url: string) {
    let family = this.fonts.get(url);
    if (family) return family;
    family = `sleipnir-font-${this.fonts.size}`;
    this.fonts.set(url, family);
    this.faces.textContent += `@font-face { font-family: "${family}"; src: url("${url}"); }\n`;
    return family;
  }

  play(url: string) {
    let sound = this.sounds.get(url);
    if (!sound) {
      sound = document.createElement("audio");
      sound.setAttribute("src", url);
      this.sounds.set(url, sound);
    }
    sound.volume = this.level;
    sound.currentTime = 0;
    void sound.play().catch(() => {});
  }
}
