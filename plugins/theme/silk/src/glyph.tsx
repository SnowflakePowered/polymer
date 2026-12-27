import type { Cocoon } from "./theme";

const icons = import.meta.glob<string>("./ui/*.svg", { eager: true, query: "?raw", import: "default" });

export function Hint(props: { name: string }) {
  return <span class="button-hint">{props.name}</span>;
}

export function Glyph(props: { name: string; theme?: Cocoon; tint?: boolean | "orange" }) {
  const sticker = () => props.tint === "orange" || !!props.theme && props.theme.settings.icon_style !== "FLAT";
  const markup = () => {
    const { theme, tint: blue } = props;
    const svg = icons["./ui/" + props.name + ".svg"] ?? icons["./ui/settings.svg"];
    if (!sticker()) return svg;
    const colors = theme?.palette;
    const sky = blue && theme?.settings.icon_style !== "ACCENT";
    const start = blue === "orange" ? "#ffbf9b" : sky ? "#8bcaff" : colors!.accent_gradient_start;
    const end = blue === "orange" ? "#ff881c" : sky ? "#519bff" : colors!.accent_gradient_end;
    const paths = svg.slice(svg.indexOf(">") + 1, svg.indexOf("</svg>"));
    return '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><defs><linearGradient id="ink" x1="0" x2="0" y1="0" y2="24" gradientUnits="userSpaceOnUse"><stop stop-color="' + start + '"/><stop offset="1" stop-color="' + end + '"/></linearGradient></defs><g fill="#fafafa" stroke="#fafafa" stroke-linejoin="round" stroke-width="4">' + paths + '</g><g fill="url(#ink)">' + paths + '</g></svg>';
  };
  return <span class={sticker() ? "glyph sticker" : "glyph"} innerHTML={markup()} />;
}

export function BackButton(props: { back(): void; home?: boolean }) {
  return <div class="return" onClick={props.back}><Hint name="B" /><Glyph name={props.home ? "home" : "back"} /></div>;
}
