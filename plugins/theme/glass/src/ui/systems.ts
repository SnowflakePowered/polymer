import simple from "../assets/collection_simple.png";
import smart from "../assets/collection_smart.png";
import app from "../assets/app.png";

const ICONS = Object.fromEntries(Object.entries(import.meta.glob<string>("../assets/systems/*.png", { eager: true, import: "default" }))
  .map(([path, url]) => [path.split("/").pop()!.replace(".png", ""), url]));

export const Systems = {
  icon: (platform: string): string | undefined => ICONS[platform],
  collection: { simple, smart },
  app,
};
