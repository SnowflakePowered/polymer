import type { MenuEntry, ShellScreen } from "@polymer-fe/theme-shell/menu";
import { FocusMotion, Transition } from "./motion";

export class MenuMotion {
  static lift(icon: HTMLElement, origin: DOMRect, { title, list }: { title: HTMLElement; list: HTMLElement }, display: ShellScreen, unit: number, returning: boolean) {
    const label = title.lastElementChild as HTMLElement;
    const dx = origin.left + origin.width / 2 - display.width * 0.28;
    const dy = origin.top + origin.height / 2 - display.height * 0.47 + 14 * unit;
    const scale = origin.width / (117 * unit);
    const start = performance.now();
    const rows = Array.from(list.children) as HTMLElement[];
    const focused = rows.find(row => row.hasAttribute("data-current"));
    const frame = (now: number) => {
      if (now !== start && !icon.isConnected) return;
      const elapsed = now - start;
      if (!returning && elapsed < 270) {
        const progress = FocusMotion.standard(elapsed / 270);
        const remaining = 1 - progress;
        const arc = Math.sin(progress * Math.PI);
        const angle = 10 * Math.sin(progress * 2 * Math.PI);
        icon.style.transform = "translate(" + dx * remaining + "px," + (dy * remaining - arc * 33 * unit) +
          "px) rotate(" + angle + "deg) scale(" + (1 + (scale - 1) * remaining) + ")";
      } else if (icon.style.transform) icon.style.transform = "";
      if (label.style.opacity !== "1") label.style.opacity = String(FocusMotion.standard((elapsed - 60) / 180));
      const reveal = elapsed - (returning ? 0 : 180);
      if (list.style.opacity !== "1") list.style.opacity = String(FocusMotion.standard(reveal / 100));
      if (reveal >= 0) {
        rows.forEach((row, i) => {
          if (row.style.opacity === "1") return;
          row.style.opacity = String(FocusMotion.standard((reveal - i * 12) / 110));
        });
      }
      focused?.style.setProperty("--reveal", String(FocusMotion.standard(reveal / 210)));
      if (reveal < Math.max(240, rows.length * 12 + 110)) requestAnimationFrame(frame);
    };
    frame(start);
  }

  static transition(row: Element, previous: MenuEntry, next: MenuEntry) {
    if (next.kind !== "choice" || previous.kind !== "choice" || next.value === previous.value) return;
    const pill = row.querySelector<HTMLElement>(".pill");
    const index = next.choices.findIndex(choice => choice.value === previous.value);
    const from = row.querySelectorAll(".segments .option")[index];
    if (!pill || !from) return;
    pill.style.opacity = "0";
    requestAnimationFrame(() => {
      if (!pill.isConnected) return;
      const a = from.getBoundingClientRect(), b = pill.parentElement!.getBoundingClientRect();
      pill.style.opacity = "1";
      if (!b.width) return;
      new Transition().run(1500, 1, t => {
        pill.style.transform = "translateX(" + (a.left - b.left) * (1 - t) + "px) scaleX(" + (t + (1 - t) * a.width / b.width) + ")";
      });
    });
  }
}
