const logos = import.meta.glob<string>("../assets/platforms/logos/*.svg", { eager: true, query: "?raw", import: "default" });
const images = import.meta.glob<string>("../assets/platforms/{bg/*.svg,systemart/*.webp}", { eager: true, query: "?url&no-inline", import: "default" });
const artwork = new Map<string, string>();

for (const [path, svg] of Object.entries(logos)) {
  const name = path.split("/").pop()!;
  const dark = svg.replaceAll(/#ffffff|rgb\(255, 255, 255\)/gi, "#202534");
  artwork.set(`logo/${name}`, `data:image/svg+xml,${encodeURIComponent(dark)}`);
  artwork.set(`logos/${name}`, `data:image/svg+xml,${encodeURIComponent(svg)}`);
}
for (const [path, url] of Object.entries(images)) {
  artwork.set(path.split("/").slice(-2).join("/").replace(/_art_blur\.svg$/, "_art_blur.png"), url);
}

export function platformArtwork(path: string) {
  const key = path.split("/").slice(-2).join("/").toLowerCase();
  if (key === "logos/.svg" || key === "logo/.svg") return "";
  return artwork.get(key.replace("/3ds.", "/n3ds."));
}
