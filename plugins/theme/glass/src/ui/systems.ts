import simple from "../assets/collection_simple.png";
import smart from "../assets/collection_smart.png";
import app from "../assets/app.png";

const ICONS = Object.fromEntries(Object.entries(import.meta.glob<string>("../assets/systems/*.png", { eager: true, import: "default" }))
  .map(([path, url]) => [path.split("/").pop()!.replace(".png", ""), url]));

let named: Map<string, string> | undefined;

export const Systems = {
  icon: (platform: string): string | undefined => ICONS[platform],
  named: (name: string): string | undefined => (named ??= new Map(Object.entries(ICONS).reverse().flatMap(([platform, url]) => {
    const machine = window.Polymer.machine(platform)?.name;
    return machine ? [[machine, url] as const] : [];
  }))).get(name),
  collection: { simple, smart },
  app,
};
