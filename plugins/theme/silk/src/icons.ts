const photos = import.meta.glob<string>("../../horizon/src/assets/platforms/photos/*.webp", {
  eager: true, import: "default", query: "?url&no-inline",
});
const outlines = import.meta.glob<string>("../../../../packages/controller-assets/assets/outlines/{switch-joycons,switch2-joycons,dualsense,dualshock4,xbox-one,virtual-boy}.svg", {
  eager: true, import: "default", query: "?raw",
});
const controllers: Record<string, string> = {
  NINTENDO_NSW: "switch-joycons", NINTENDO_NS2: "switch2-joycons", NINTENDO_VB: "virtual-boy",
  SONY_PS4: "dualshock4", SONY_PS5: "dualsense", MICROSOFT_XBO: "xbox-one", MICROSOFT_XBS: "xbox-one",
};

const paths: Record<string, string> = {
  volume: "M2 9h4l6-5v16l-6-5H2ZM15 8q4 4 0 8l-1.5-1.5q2.5-2.5 0-5ZM18 4q8 8 0 16l-1.5-1.5q6.5-6.5 0-13Z",
  save: "M3 3h15l3 3v15H3ZM7 4v6h9V4Zm0 10v5h10v-5Z",
  load: "M11 2h2v10l4-4 1.5 1.5L12 16l-6.5-6.5L7 8l4 4ZM3 15h2v4h14v-4h2v6H3Z",
  pause: "M5 4h5v16H5ZM14 4h5v16h-5Z",
  power: "M11 2h2v10h-2ZM7 4l1 2a7 7 0 1 0 8 0l1-2a9.2 9.2 0 1 1-10 0Z",
  shader: "M12 2l10 5-10 5L2 7Zm-10 9 2-1 8 4 8-4 2 1-10 5Zm0 5 2-1 8 4 8-4 2 1-10 5Z",
  all: "M3 3h8v8H3zM13 3h8v8h-8zM3 13h8v8H3zM13 13h8v8h-8z",
  favorites: "M12 21C10 19 2 14 2 8.4 2 3 9 1 12 6c3-5 10-3 10 2.4C22 14 14 19 12 21Z",
  recent: "M12 2a10 10 0 1 0 .01 0M11 6h2v5l4 2-1 2-5-3Z",
  most_played: "M5 3h14v2h4v3c0 4-3 6-6 6l-4 3v2h5v2H6v-2h5v-2l-4-3C4 14 1 12 1 8V5h4zM5 7H3v1q0 3 3 4ZM19 7l-1 5q3-1 3-4V7Z",
  newly_added: "M10 3h4v7h7v4h-7v7h-4v-7H3v-4h7z",
  unplayed: "M6 3v18l15-9Z",
  random: "M5 2h14q3 0 3 3v14q0 3-3 3H5q-3 0-3-3V5q0-3 3-3ZM5 5v3h3V5Zm5.5 5.5v3h3v-3ZM16 16v3h3v-3Z",
  hidden: "M3 2l19 19-2 1L1 4ZM2 12q2-3 4-4l10 10Q8 21 2 12ZM9 6q8-3 13 6l-3 4Z",
  folder: "M2 6Q2 4 4 4h6l3 3h7q2 0 2 2v9q0 2-2 2H4q-2 0-2-2Z",
  search: "M10 2a8 8 0 1 0 4.5 14.6l5.5 5.5 2-2-5.5-5.5A8 8 0 0 0 10 2m0 3a5 5 0 1 1-.01 0Z",
  settings: "M2 5h9V3h4v2h7v2h-7v2h-4V7H2Zm0 6h4V9h4v2h12v2H10v2H6v-2H2Zm0 6h12v-2h4v2h4v2h-4v2h-4v-2H2Z",
  edit: "m4 15 11-11 5 5L9 20l-6 1Zm12-12 2-2 5 5-2 2Z",
  sort: "M2 4h13v3H2Zm0 6h10v3H2Zm0 6h7v3H2Zm14-7h3v7h4l-5.5 6-5.5-6h4Z",
  play: "M6 3v18l15-9Z",
  controller: "M7 5h10q4 0 5 7l1 6q0 4-4 1l-3-3H8l-3 3q-4 3-4-1l1-6q1-7 5-7M6 8v2H4v2h2v2h2v-2h2v-2H8V8Zm9 3v2h2v-2Zm3-3v2h2V8Z",
  handheld: "M4 5h16q3 0 3 4v6q0 4-3 4H4q-3 0-3-4V9q0-4 3-4ZM6 7v10h12V7ZM2 9v2h2V9Zm18 4v2h2v-2Z",
  arcade: "M5 2h14l2 4-2 7 3 4v5H2v-5l3-4-2-7Zm1 4 1 7h10l1-7Zm0 11v2h6v-2Z",
};

export class Icons {
  static photo(id: string) {
    const key = ({ NINTENDO_N3DS: "NINTENDO_3DS", NINTENDO_DSI: "NINTENDO_NDS" } as Record<string, string>)[id] ?? id;
    return photos["../../horizon/src/assets/platforms/photos/" + key + ".webp"];
  }

  static symbol(key: string) {
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    const path = document.createElementNS(svg.namespaceURI, "path");
    path.setAttribute("fill", "currentColor");
    path.setAttribute("fill-rule", "evenodd");
    path.setAttribute("d", paths[key] ?? paths.folder);
    svg.append(path);
    return svg;
  }

  static platform(id: string) {
    if (id.startsWith("ARCADE")) return "arcade";
    return /_(NSW|NS2|PSV|VB|SV)$/.test(id) ? "handheld" : "controller";
  }

  static outline(id: string) {
    return outlines["../../../../packages/controller-assets/assets/outlines/" + controllers[id] + ".svg"];
  }
}
