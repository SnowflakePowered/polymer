import type { GameAchievements, LibraryAchievements } from "@polymer-fe/frontend/achievements";
import type { InputAction, NavigationRouter } from "@polymer-fe/frontend/navigation";
import { Color } from "./color";
import { Overlay, type MenuStyle, type ShellScreen } from "./menu";

const STEPS: Readonly<Record<string, number>> = { up: -1, down: 1 };

export class AchievementsOverlay extends Overlay {
  private cursor = 0;
  private unsubscribe: () => void;

  constructor(screen: ShellScreen, style: MenuStyle, router: NavigationRouter, host: HTMLElement, library: LibraryAchievements, path: string, private set: GameAchievements, closed: () => void) {
    super(screen, style, router, host, closed);
    this.unsubscribe = library.onChange(() => void library.load(path).then(set => {
      if (!this.node.isConnected) return;
      if (!set) return this.close();
      this.set = set;
      this.render();
    }));
    this.render();
  }

  close() {
    this.unsubscribe();
    super.close();
  }

  private get rowHeight() {
    return this.style.text.size * 3.2;
  }

  private get visible() {
    return Math.max(1, Math.floor((this.screen.height * 0.9 - this.style.title.size * 1.5 - this.style.footer.size * 2) / this.rowHeight));
  }

  protected handle(action: InputAction) {
    if (action.type === "back" || action.type === "pause" || action.type === "confirm") return this.close(), true;
    const delta = action.type === "move" ? STEPS[action.direction ?? ""] ?? 0 : action.type === "previous" ? -this.visible : action.type === "next" ? this.visible : 0;
    this.cursor = Math.max(0, Math.min(this.set.achievements.length - 1, this.cursor + delta));
    this.render();
    return true;
  }

  private render() {
    const { style, screen, set, rowHeight, visible } = this;
    const panel = style.panel(Math.min(screen.height * 1.4, screen.width * 0.95));
    const title = document.createElement("div");
    title.style.cssText = `flex:none;text-align:center;text-transform:uppercase;padding-top:${style.title.size * 0.25}px;${style.font(style.title)}`;
    title.textContent = "Achievements";
    const summary = document.createElement("div");
    summary.style.cssText = `flex:none;text-align:center;padding-bottom:${style.footer.size * 0.5}px;${style.font(style.footer)}`;
    summary.textContent = `${set.completion.unlocked} of ${set.completion.total} earned`;
    const list = document.createElement("div");
    list.style.cssText = `display:flex;flex-direction:column;border-top:1px solid ${Color.css(style.separator)}`;
    const first = Math.max(0, Math.min(this.cursor - Math.floor(visible / 2), set.achievements.length - visible));
    set.achievements.slice(first, first + visible).forEach((achievement, index) => {
      const selected = first + index === this.cursor;
      const color = Color.css(selected ? style.selected : style.text.color);
      const background = selected ? `linear-gradient(to right, ${Color.css(style.selector)}, ${Color.css(style.selectorEnd)})` : "transparent";
      const row = document.createElement("div");
      row.style.cssText = `display:flex;align-items:center;gap:${rowHeight * 0.2}px;flex:none;height:${rowHeight}px;padding:0 ${rowHeight * 0.2}px;border-bottom:1px solid ${Color.css(style.separator)};background:${background};${style.font(style.text)};color:${color}`;
      const badge = document.createElement("img");
      badge.setAttribute("src", achievement.unlocked ? achievement.badgeUrl : achievement.badgeLockedUrl);
      badge.style.cssText = `flex:none;width:${rowHeight * 0.75}px;height:${rowHeight * 0.75}px;border-radius:4px`;
      const text = document.createElement("div");
      text.style.cssText = "display:flex;flex-direction:column;flex:1;min-width:0";
      const lines = [achievement.title, achievement.description];
      if (achievement.unlocked) lines.push(`Earned ${new Date(achievement.unlocked.at).toLocaleDateString()}${achievement.unlocked.hardcore ? " · Hardcore" : ""}`);
      lines.forEach((content, line) => {
        const node = document.createElement("div");
        node.style.cssText = `white-space:nowrap;overflow:hidden;text-overflow:ellipsis;line-height:1.15;font-size:${style.text.size * (line ? 0.7 : 1)}px`;
        node.textContent = content;
        text.appendChild(node);
      });
      const points = document.createElement("span");
      points.style.cssText = "flex:none;font-variant-numeric:tabular-nums";
      points.textContent = String(achievement.points);
      row.append(badge, text, points);
      list.appendChild(row);
    });
    panel.append(title, summary, list);
    this.node.textContent = "";
    this.node.appendChild(panel);
  }
}
