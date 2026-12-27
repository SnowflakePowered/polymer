import type { Cocoon } from "./theme";

const icons = import.meta.glob<string>("./ui/*.svg", { eager: true, query: "?raw", import: "default" });

export class Glyph {
  static icon(key: string, theme?: Cocoon, blue: boolean | "orange" = false) {
    const node = document.createElement("span");
    node.className = "glyph";
    const svg = icons["./ui/" + key + ".svg"] ?? icons["./ui/settings.svg"];
    if (blue !== "orange" && (!theme || theme.settings.icon_style === "FLAT")) {
      node.innerHTML = svg;
      return node;
    }
    node.classList.add("sticker");
    const colors = theme?.palette;
    const sky = blue && theme?.settings.icon_style !== "ACCENT";
    const start = blue === "orange" ? "#ffbf9b" : sky ? "#8bcaff" : colors!.accent_gradient_start;
    const end = blue === "orange" ? "#ff881c" : sky ? "#519bff" : colors!.accent_gradient_end;
    const paths = svg.slice(svg.indexOf(">") + 1, svg.indexOf("</svg>"));
    node.innerHTML = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><defs><linearGradient id="ink" x1="0" x2="0" y1="0" y2="24" gradientUnits="userSpaceOnUse"><stop stop-color="' + start + '"/><stop offset="1" stop-color="' + end + '"/></linearGradient></defs><g fill="#fafafa" stroke="#fafafa" stroke-linejoin="round" stroke-width="4">' + paths + '</g><g fill="url(#ink)">' + paths + '</g></svg>';
    return node;
  }

  static hint(key: string) {
    const hint = document.createElement("span");
    hint.className = "button-hint";
    hint.textContent = key;
    return hint;
  }
}
