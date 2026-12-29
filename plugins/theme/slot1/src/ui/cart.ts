import { createEffect, createMemo, createSignal, onCleanup, type Accessor } from "solid-js";
import { createResource } from "@polymer-fe/solid/state";
import type { LibraryShowcase, LibraryState } from "@polymer-fe/frontend/library-state";
import studio from "./studio.wgsl?raw";
import motion from "./motion.wgsl?raw";
import foil from "./foil.wgsl?raw";

type Vector = [number, number, number];
type Matrix = [Vector, Vector, Vector];

const MODELS: Record<string, string> = {
  NINTENDO_GB: "gb", NINTENDO_GBC: "gbc", NINTENDO_GBA: "gba", NINTENDO_NDS: "nds", NINTENDO_DSI: "nds", NINTENDO_3DS: "3ds", NINTENDO_N3DS: "3ds",
  NINTENDO_N64: "n64", NINTENDO_N64DD: "n64", NINTENDO_NES: "nes", NINTENDO_FDS: "nes", NINTENDO_SNES: "snes_us", NINTENDO_SFT: "snes_us", NINTENDO_BS: "snes_us",
  NINTENDO_NSW: "switch", NINTENDO_NS2: "switch", SEGA_GEN: "genesis", SEGA_32X: "genesis", SNK_NG: "neogeo", SNK_NGP: "ngp", SNK_NGPC: "ngpc",
  SONY_PSP: "psp", SONY_PSV: "vita",
};
const SQUASHED = new Set(["gba", "snes_us", "n64", "psp"]);
const HIDDEN = `data:text/plain;base64,${btoa("fn finish(input: FinishInput) -> Surface { discard; return Surface(); }")}`;
const COATINGS = import.meta.glob<string>("./finishes/*.wgsl", { eager: true, query: "?raw", import: "default" });
const DISC_COATINGS = import.meta.glob<string>("./discs/*.wgsl", { eager: true, query: "?raw", import: "default" });

const STICKERS: Record<string, string> = {
  android: ".085 .09 .915 .92",
  gb: ".115 .28 .885 .875", gbc: ".115 .28 .885 .875", gbc_dual_mode: ".13 .375 .855 .927",
  gba: ".135 .228 .865 .88", nds: ".08 .05 .92 .92", "3ds": ".09 .09 .857 .905",
  n64: ".273 .095 .727 .905", nes: ".4 .005 .865 .68",
  snes_us: ".2 .012 .8 .44", snes_pal: ".104 .062 .89 .463",
  genesis: ".185 .01 .815 .9", megadrive: ".185 .01 .815 .9",
  switch: ".1 .106 .897 .855", vita: ".06 .05 .94 .865", psp: ".056 .062 .946 .94",
  neogeo: ".265 .01 .735 .48", ngp: ".102 .215 .898 .7", ngpc: ".102 .215 .898 .7",
};
const CROPS = ["0 0 1 1", ...Object.values(STICKERS)].map(rect => `vec4f(${rect.split(" ").map(Number).join(", ")})`);
const SHADERS = Object.fromEntries(Object.entries({ ...COATINGS, ...DISC_COATINGS }).flatMap(([path, code]) => {
  const id = path.split("/").pop()!.split(".")[0];
  const shared = code.includes("casing(") || code.includes("motion_") ? motion : "";
  const label = id === "sticker" ? `const crops = array(${CROPS.join(", ")});\n${foil}` : "";
  const source = path in DISC_COATINGS ? [foil, code] : [studio, shared, label, code];
  const shader = source.join("\n");
  const encode = (text: string) => `data:text/plain;base64,${btoa(text)}`;
  if (!label && !(path in DISC_COATINGS)) return [[id, encode(shader)]];
  return [[id, encode(shader.replaceAll("input.time", "0.0"))], [`${id}_animated`, encode(shader)]];
}));
const DISCS = new Set(["SONY_PSX", "SONY_PS2", "SONY_PS3", "NINTENDO_GCN", "NINTENDO_WII", "NINTENDO_WIIU", "SEGA_DC", "SEGA_SAT", "SEGA_CD", "SEGA_32X_CD", "SNK_NGCD", "NEC_PCECD"]);

const DEGREES = Math.PI / 180;
const CAMERA: Vector = [0, 0.262207, -15.841];
const TAN_HALF_FOV = Math.tan(10 * DEGREES);
const SELECTED_POSITION: Vector = [0, 0.45, 0];
const SELECTED_ROTATION: Vector = [-70, 0, 20];
const SELECTED_SCALE = 1.4;
const SPACING = 4;
const BOX = 80;
const SIZE = 0.7 * Math.hypot(SELECTED_POSITION[1] - CAMERA[1], CAMERA[2]) / SELECTED_SCALE;

export type CartModel = { src: string; disc: boolean; id: string };
export type CartLabel = { src?: string; scan?: boolean; ratio?: number; pending?: boolean };
export type CartLook = { finish?: string; color?: string; foil?: string; name?: string; x?: number; y?: number; zoom?: number; rotation?: number };
type Bindings = Record<`data-${string}`, string | undefined>;
export type CartPose = { x: number; y: number; zoom: number; orbit: string; orientation: string };
export type Spacing = { layout: number; selected: number };
type Ease = (t: number) => number;
type Segment<T> = [start: number, duration: number, target: T, ease: Ease];
type Insert = { position: Segment<Vector>[]; rotation: Segment<Vector>[]; scale: Segment<number>[]; spin: Segment<number>[] };

const linear: Ease = t => t;
const backOut: Ease = t => 1 + 2.70158 * (t - 1) ** 3 + 1.70158 * (t - 1) ** 2;
const backInOut: Ease = t => {
  const s = 1.70158 * 1.525;
  return t < 0.5 ? (2 * t) ** 2 * ((s + 1) * 2 * t - s) / 2 : ((2 * t - 2) ** 2 * ((s + 1) * (2 * t - 2) + s) + 2) / 2;
};
const expoIn: Ease = t => t === 0 ? 0 : 2 ** (10 * t - 10);
const expoOut: Ease = t => t >= 1 ? 1 : 1.001 * (1 - 2 ** (-10 * Math.max(0, t)));
const elasticOut: Ease = t => t === 0 || t === 1 ? t : 2 ** (-10 * t) * Math.sin((t - 0.075) * 2 * Math.PI / 0.3) + 1;
const sineInOut: Ease = t => (1 - Math.cos(Math.PI * t)) / 2;

/**
 * Socket's carousel, seen through one camera: each slot's position, rotation and scale from
 * Socket's layout, projected to a screen position and re-expressed as a per-cart orbit, because
 * every cart draws in its own `<model-viewer>`. Socket's selectables carry a -90° pitch that the
 * exported models already include, so their rotations are composed with its inverse.
 */
export class CartStage {
  static readonly box = BOX;
  static readonly density = Math.min(window.devicePixelRatio || 1, 2);

  static model(platform: string, label: CartLabel): CartModel {
    const disc = DISCS.has(platform);
    let id = disc ? "disc" : MODELS[platform] ?? "genesis";
    if (id === "snes_us" && label.ratio && label.ratio < 1.52) id = "snes_pal";
    if (id === "gbc" && label.scan) id = "gbc_dual_mode";
    return { src: `${import.meta.env.BASE_URL}models/${id}.glb`, disc, id };
  }

  /** The casing finishes, in display order, with the tint each uses when no color is chosen. */
  static readonly finishes: readonly { id: string; color: string }[] = [
    "opaque", "translucent", "clear", "glitter", "metallic", "flame", "lava", "aurora", "galaxy", "pearl", "ocean", "electric", "neon",
  ].map(id => ({ id, color: id === "flame" ? "#1f1a1a" : id === "neon" ? "#ff33d9" : "#ffffff" }));

  static readonly discFinishes: readonly string[] = ["silver", "gold", "black", "azo_blue", "cyanine", "violet", "holographic", "mirror", "frosted", "copper"];
  static readonly foils = ["Holo Foil", "Cosmos Holo", "Golden Ticket", "Radiant", "Rainbow Rare", "Hot Rod Flames", "Thunderstruck", "Hex Prism", "Racing Stripes", "Tiger", "Digital Camo", "Code Rain", "Starlight", "Dragon Scales", "Checkered Flag"];

  static readonly colors: Readonly<Record<string, string>> = {
    gray: "#a9aaa4", black: "#232323", white: "#f2efe6", beige: "#d8cbb0", brown: "#7a5230", red: "#ff1a00", orange: "#e04a2a", yellow: "#fffb00",
    green: "#24d85a", emerald: "#10f8ab", teal: "#3fa4a0", blue: "#2f6fb0", purple: "#6a4c9c", lavender: "#7c6a8a", pink: "#e0799f", gold: "#cda434", silver: "#c9c9cf",
  };

  /** The `<model-viewer>` material bindings that put `label` and `look` on `model`. */
  static bindings(model: CartModel, label: CartLabel, look?: CartLook): Bindings {
    const crop = !label.scan ? 0 : model.disc ? 1 : Object.keys(STICKERS).indexOf(model.id) + 1;
    const style = CartStage.foils.indexOf(look?.foil ?? "") + 1;
    const animation = [2, 6, 12, 13].includes(style) ? "_animated" : "";
    const packed = crop * 10000 + style * 400 + (look?.rotation ?? 0) + 180;
    const params = [look?.x ?? 0, look?.y ?? 0, look?.zoom ?? 1, packed].join(" ");
    if (model.disc) {
      const shader = CartStage.discFinishes.includes(look?.finish ?? "") ? `disc_${look!.finish}` : "disc";
      return {
        "data-disc-shader": SHADERS[shader], "data-disc-params": "0",
        "data-disc_label-shader": SHADERS[shader + animation], "data-disc_label-params": params, "data-disc_label-src": label.src,
      };
    }
    const finish = CartStage.finishes.find(entry => entry.id === look?.finish);
    const glass = finish?.id === "clear" || finish?.id === "translucent";
    const color = finish && (CartStage.colors[look?.color ?? ""] ?? finish.color);
    const sheen = model.id === "nds" ? 0.879 : ["gba", "n64", "vita"].includes(model.id) ? 0.4 : 0;
    return {
      "data-label-src": label.src,
      "data-label-shader": SHADERS["sticker" + animation],
      "data-label-params": params,
      "data-casing-shader": glass ? HIDDEN : SHADERS[finish?.id ?? "original"],
      "data-casing-params": String(sheen),
      "data-casing-color": glass ? undefined : color,
      "data-glass-shader": glass ? SHADERS.glass : HIDDEN,
      "data-glass-color": glass ? color : undefined,
      "data-glass-params": finish?.id === "translucent" ? "1" : "0",
      "data-internals-shader": model.id === "gbc_dual_mode" ? SHADERS.original : undefined,
      "data-contacts-shader": model.id === "switch" ? SHADERS.contacts : undefined,
    };
  }

  private static readonly LOOKS_KEY = "slot1.looks";
  private static readonly lookStore = createSignal<Record<string, CartLook>>({});
  private static looksLoaded = false;

  /** The finish and color chosen for the game at `path`. */
  static look(path: string | undefined): CartLook | undefined {
    if (!CartStage.looksLoaded) {
      CartStage.looksLoaded = true;
      void Promise.resolve(localStorage.getItem(CartStage.LOOKS_KEY)).then(saved => { if (saved) CartStage.lookStore[1](JSON.parse(saved)); });
    }
    return path ? CartStage.lookStore[0]()[path] : undefined;
  }

  static setLook(path: string, look: CartLook): void {
    const looks = { ...CartStage.lookStore[0](), [path]: look };
    CartStage.lookStore[1](looks);
    void localStorage.setItem(CartStage.LOOKS_KEY, JSON.stringify(looks));
  }

  /** The game's scraped disc or cart label, else its box art, once the scraped media is known. */
  private static readonly showcases = new Map<string, LibraryShowcase>();

  static label(library: LibraryState, game: Accessor<{ path: string; artwork?: string; scraping?: unknown } | undefined>): Accessor<CartLabel> {
    const [showcase, { refetch }] = createResource(() => game()?.path, path => library.showcase(path).catch((): LibraryShowcase => ({})).then(found => {
      CartStage.showcases.set(path, found);
      return found;
    }));
    createEffect(() => !!game()?.scraping, (active, previous) => { if (previous && !active) void refetch(); });
    return () => {
      const current = game();
      const known = current && (showcase.loading ? CartStage.showcases.get(current.path) : showcase());
      if (!known) return { pending: true };
      const scanned = known.label;
      return { src: scanned ?? known.cover ?? current?.artwork, scan: !!scanned, ratio: known.labelRatio };
    };
  }

  /** Seconds since mount, advanced every animation frame, for Socket's idle wobble. */
  static clock(): Accessor<number> {
    const [time, setTime] = createSignal(0);
    const start = performance.now();
    let frame = requestAnimationFrame(function tick(now) {
      setTime((now - start) / 1000);
      frame = requestAnimationFrame(tick);
    });
    onCleanup(() => cancelAnimationFrame(frame));
    return time;
  }

  static readonly ease = sineInOut;

  /**
   * The pitch and yaw, in degrees, that any player's right stick has turned the cart, advanced on
   * each tick of `time`. With `settle`, the cart eases back to rest once the stick is released.
   */
  static turning(time: Accessor<number>, settle = false): Accessor<[number, number]> {
    let last: number | undefined;
    return createMemo<[number, number]>((previous = [0, 0]) => {
      const now = time();
      const elapsed = now - (last ?? now);
      last = now;
      const [tilt, swivel] = previous;
      const stick = window.Polymer.controllers.players.map(player => window.Polymer.input.get(player.index)?.rightStick).find(value => value && Math.hypot(...value) > 8000);
      if (stick) {
        const step = (value: number) => value / 32767 * 180 * elapsed;
        return [Math.max(-80, Math.min(80, tilt + step(stick[1]))), (swivel + step(stick[0])) % 360];
      }
      if (!settle || (!tilt && !swivel)) return previous;
      const keep = Math.exp(-elapsed * 6);
      const rest = swivel > 180 ? swivel - 360 : swivel < -180 ? swivel + 360 : swivel;
      return Math.abs(tilt) + Math.abs(rest) < 0.05 ? [0, 0] : [tilt * keep, rest * keep];
    });
  }

  static readonly wideDuration = 0.3;
  static readonly compactDuration = 0.14;

  static spacing(from: Spacing, compact: boolean, elapsed: number): Spacing {
    const t = Math.min(1, Math.max(0, elapsed / (compact ? CartStage.compactDuration : CartStage.wideDuration)));
    const target = compact ? 1 : 0;
    return {
      layout: from.layout + (target - from.layout) * expoOut(t),
      selected: from.selected + (target - from.selected) * backOut(t),
    };
  }

  static pose(offset: number, time: number, turn: [number, number] = [0, 0], spacing?: Spacing, entry = 1, width = Infinity): CartPose {
    const socket = -offset;
    const weight = Math.max(0, 1 - Math.abs(offset));
    const side: Vector = [socket * SPACING, 0, Math.abs(socket) * SPACING * 0.5 + 0.3];
    const compact = spacing?.layout ?? 0;
    const [packed, k] = compact ? CartStage.packedSide(socket, weight) : [side, 1] as const;
    const outer = Math.abs(socket) > 2.5 && compact > 0;
    const edge = outer && compact < 1 ? CartStage.packedSide(socket + Math.sign(socket), 0)[0] : side;
    const angle = Math.sign(socket) * Math.min(1, Math.abs(socket));
    const outside = 100 * (Math.abs(side[0]) / TAN_HALF_FOV - SIZE) > width * (side[2] - CAMERA[2]);
    const facing = outer || outside ? 1 : Math.round(compact * 32) / 32;
    const sideRotation = CartStage.mix([-90, angle * -10, 0], SELECTED_ROTATION, facing);
    let position = CartStage.mix(CartStage.mix(edge, packed, compact), SELECTED_POSITION, weight);
    let rotation = CartStage.mix(sideRotation, SELECTED_ROTATION, weight);
    const sideScale = 1 + (0.8 * k - 1) * (outer ? 1 : compact);
    const selectedScale = SELECTED_SCALE + (0.8 * 1.3 - SELECTED_SCALE) * (spacing?.selected ?? 0);
    const scale = sideScale + (selectedScale - sideScale) * weight;
    if (entry < 0.6) {
      const spacing = SPACING + (1 - SPACING) * compact;
      const start: Vector = socket ? [(socket + Math.sign(socket) * 2) * spacing, 0, side[2]] : [0, 3, -2];
      const angles: Vector = socket ? [-90, -45 * Math.sign(socket), 0] : [-180, 0, 90];
      const t = expoOut(socket ? (entry - Math.abs(socket) * 0.05) / 0.25 : entry / 0.3);
      position = CartStage.mix(start, position, t);
      rotation = CartStage.mix(angles, rotation, t);
    }
    const idle = Math.max(0, 2 * weight - 1);
    if (idle) {
      const wobble = CartStage.wobble(time);
      position[1] += Math.sin(time * 2.5) * 0.08 * idle;
      rotation = rotation.map((angle, axis) => angle + (wobble[axis] - SELECTED_ROTATION[axis]) * idle) as Vector;
    }
    if (!spacing) return CartStage.place(position, rotation, scale, 0, turn);
    const camera = CartStage.mix([angle * SPACING, 0, SPACING * 0.5 + 0.3], SELECTED_POSITION, facing + weight * (1 - facing));
    return CartStage.place(position, rotation, scale, 0, turn, camera);
  }

  private static packedSide(socket: number, weight: number): [Vector, number] {
    const x = socket + Math.sign(socket) * 0.7 * (1 - weight);
    const y = -0.07 * socket ** 2;
    const along = Math.cos(-70 * DEGREES) * (y * Math.cos(20 * DEGREES) - x * Math.sin(20 * DEGREES));
    const push = (-Math.abs(socket) * 0.3 - along) / (along / -CAMERA[2] + Math.sin(-70 * DEGREES));
    const k = 1 - push / CAMERA[2];
    return [[x * k, SELECTED_POSITION[1] + y * k, push], k];
  }

  /** Seconds Socket's insert animation takes for a platform's model. */
  static insertDuration(platform: string): number {
    return Math.max(...Object.values(CartStage.insert(platform)).flat().map(([start, duration]) => start + duration));
  }

  static downloading(platform: string, time: number): CartPose {
    const disc = DISCS.has(platform);
    const rotation: Vector = disc ? [-90, 0, 0] : [-82, 18 * Math.sin(time * 1.5), 0];
    return CartStage.place(SELECTED_POSITION, rotation, SELECTED_SCALE, disc ? time * 180 : 0);
  }

  /**
   * The selected cart `elapsed` seconds into Socket's insert: a hop while it turns square to the
   * camera (carts spin a full turn, discs spin twice in their own plane), then a drop out of frame.
   */
  static inserting(platform: string, wobbled: number, elapsed: number): CartPose {
    const track = CartStage.insert(platform);
    const play = <T extends number | Vector>(from: T, segments: Segment<T>[]) => segments.reduce((value, [start, duration, target, ease]) => {
      if (elapsed <= start) return value;
      const weight = ease(Math.min(1, (elapsed - start) / duration));
      return (typeof value === "number" ? value + ((target as number) - value) * weight : CartStage.mix(value as Vector, target as Vector, weight)) as T;
    }, from);
    return CartStage.place(play(SELECTED_POSITION, track.position), play(CartStage.wobble(wobbled), track.rotation),
      play(SELECTED_SCALE, track.scale), play(0, track.spin));
  }

  private static insert(platform: string): Insert {
    const [x, y, z] = SELECTED_POSITION;
    const hop: Segment<Vector> = [0, 0.15, [x, y + 0.5, z - 0.2], backOut];
    if (DISCS.has(platform)) return {
      position: [hop, [0.3, 0.3, [x, -2.5, z], expoIn], [0.8, 0.8, [x, -3.5, z], linear]],
      rotation: [[0, 0.2, [-90, 0, 0], linear]],
      scale: [[0.3, 0.05, 1.2, linear], [0.6, 0.2, SELECTED_SCALE, elasticOut]],
      spin: [[0, 0.3, 720, linear]],
    };
    const model = MODELS[platform] ?? "genesis";
    const rotation: Segment<Vector>[] = [[0, 0.2, [-90, model === "psp" ? 0 : 359.999, 0], linear]];
    if (SQUASHED.has(model)) return {
      position: [hop, [0.2, 0.3, [x, -3.5, z], expoIn]], rotation,
      scale: [[0.2, 0.05, 1.2, linear], [0.5, 0.2, SELECTED_SCALE, elasticOut]], spin: [],
    };
    return {
      position: [hop, [0.2, 0.2, [x, -3.8, z], expoIn], [0.4, 0.12, [x, -3.4, z], backOut], [0.65, 0.2, [x, -3.8, z], backInOut]],
      rotation, scale: [], spin: [],
    };
  }

  private static wobble(time: number): Vector {
    const wobble: Vector = [Math.sin(time * 1.5) * 3, Math.cos(time * 1.2) * 1.5, Math.sin(time * 1.8) * 2.4];
    return SELECTED_ROTATION.map((angle, axis) => angle + wobble[axis]) as Vector;
  }

  private static place(position: Vector, rotation: Vector, scale: number, spin = 0, turn: [number, number] = [0, 0], cameraTarget?: Vector): CartPose {
    const toCart = (cameraTarget ?? position).map((value, axis) => value - CAMERA[axis]) as Vector;
    const distance = Math.hypot(...toCart);
    const theta = Math.atan2(-toCart[0], -toCart[2]) / DEGREES;
    const phi = Math.acos(-toCart[1] / distance) / DEGREES;
    const diameter = 100 * SIZE * scale / Math.hypot(position[0] - CAMERA[0], position[1] - CAMERA[1], position[2] - CAMERA[2]);
    return {
      x: -50 * (position[0] - CAMERA[0]) / ((position[2] - CAMERA[2]) * TAN_HALF_FOV),
      y: -50 * (position[1] - CAMERA[1]) / ((position[2] - CAMERA[2]) * TAN_HALF_FOV),
      zoom: cameraTarget ? diameter / 70 : 1,
      orbit: `${theta.toFixed(2)}deg ${phi.toFixed(2)}deg ${(100 * BOX / (cameraTarget ? 70 : diameter)).toFixed(1)}%`,
      orientation: CartStage.orientation(rotation, spin, turn),
    };
  }

  private static mix(from: Vector, to: Vector, weight: number): Vector {
    return from.map((value, axis) => value + (to[axis] - value) * weight) as Vector;
  }

  /** Godot's YXZ Euler rotation, then a spin about the model's own Y, composed with +90° pitch, as model-viewer's roll, pitch and yaw. */
  private static orientation([x, y, z]: Vector, spin: number, [tilt, swivel]: [number, number] = [0, 0]): string {
    const axis = (angle: number, build: (cos: number, sin: number) => Matrix) => build(Math.cos(angle * DEGREES), Math.sin(angle * DEGREES));
    const pitch = (angle: number) => axis(angle, (c, s) => [[1, 0, 0], [0, c, -s], [0, s, c]]);
    const yaw = axis(y, (c, s) => [[c, 0, s], [0, 1, 0], [-s, 0, c]]);
    const roll = axis(z, (c, s) => [[c, -s, 0], [s, c, 0], [0, 0, 1]]);
    const multiply = (a: Matrix, b: Matrix) => a.map(row => [0, 1, 2].map(column => row[0] * b[0][column] + row[1] * b[1][column] + row[2] * b[2][column])) as Matrix;
    const turn = axis(spin, (c, s) => [[c, 0, s], [0, 1, 0], [-s, 0, c]]);
    const user = multiply(axis(swivel, (c, s) => [[c, 0, s], [0, 1, 0], [-s, 0, c]]), pitch(tilt));
    const m = multiply(user, multiply(multiply(multiply(multiply(yaw, pitch(x)), roll), turn), pitch(90)));
    const b = Math.asin(Math.max(-1, Math.min(1, -m[1][2])));
    const a = Math.atan2(m[0][2], m[2][2]);
    const c = Math.atan2(m[1][0], m[1][1]);
    return `${(c / DEGREES).toFixed(2)}deg ${(b / DEGREES).toFixed(2)}deg ${(a / DEGREES).toFixed(2)}deg`;
  }
}
