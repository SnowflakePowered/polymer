import type { FilterChain, ShaderPreset, ShaderPresetEntry } from "./polymer";
import type { LaunchInstance, Resolution } from "./types/emulator";

const STORAGE_KEY = "polymer.shaders";
const INPUT_SIZES = ["160x144", "240x160", "256x224", "256x240", "320x224", "320x240", "480x272", "640x480"];
export const INPUT_SIZE_PROMPT = {
  id: 0, kind: "keyboard" as const, title: "Input resolution", text: "Width x height, e.g. 320x240", initialText: "", error: null, buttons: [],
};

const PLATFORM_INPUTS: Readonly<Partial<Record<string, Resolution>>> = {
  ATARI_LYNX: [160, 102],
  BANDAI_WS: [224, 144],
  BANDAI_WSC: [224, 144],
  NINTENDO_GB: [160, 144],
  NINTENDO_GBC: [160, 144],
  NINTENDO_GBA: [240, 160],
  NINTENDO_NES: [256, 240],
  NINTENDO_SNES: [256, 224],
  SEGA_GG: [160, 144],
  SNK_NGP: [160, 152],
  SNK_NGPC: [160, 152],
  SONY_PSP: [480, 272],
};

/** The shader chosen for a platform, as a path inside the shader folder. */
export interface PlatformShader {
  readonly preset: string | null;
  readonly enabled: boolean;
  readonly inputSize?: "capture" | Resolution;
}

export interface ShaderTarget {
  attachShader(preset: ShaderPreset): FilterChain;
}

const DEFAULT_SHADER: PlatformShader = Object.freeze({ preset: null, enabled: true });

/**
 * Applies, saves and toggles the shader chosen for each platform while a game
 * is presented. Choices persist in `localStorage`, shared by every theme.
 */
export class PlatformShaders {
  #platform?: string;
  #target?: () => ShaderTarget | undefined;
  #chain?: FilterChain;
  #version = 0;
  readonly #reported = new Map<number, Resolution>();
  #appliedInput?: Resolution;
  #launch?: LaunchInstance;
  #probe = 0;
  #setting: PlatformShader = DEFAULT_SHADER;

  static search(query: string, limit = 20): Promise<ShaderPresetEntry[]> {
    return window.Polymer.shaders.search(query, { limit });
  }

  static list(): Promise<ShaderPresetEntry[]> {
    return window.Polymer.shaders.list();
  }

  static presetName(preset: string | null | undefined): string {
    return preset?.split("/").pop()?.replace(/\.slangp$/i, "") ?? "None";
  }

  async setting(platform: string): Promise<PlatformShader> {
    return { inputSize: undefined, ...((await PlatformShaders.#settings())[platform] ?? DEFAULT_SHADER) };
  }

  automaticInputSize(): Resolution | undefined {
    const surfaces = this.#launch?.request.surfaces;
    if (surfaces && surfaces.length > 1) {
      const visible = surfaces.map(surface => ({ size: this.#reported.get(surface.index) ?? surface.resolution, box: surface.attach.getBoundingClientRect() }))
        .filter(({ box }) => box.width > 0 && box.height > 0);
      if (visible.length === 1) return visible[0].size;
      if (visible.length !== 2) return undefined;
      const [{ size: a, box: first }, { size: b, box: second }] = visible;
      if (!a || !b) return undefined;
      if (first.bottom <= second.top || second.bottom <= first.top) return [Math.max(a[0], b[0]), a[1] + b[1]];
      if (first.right <= second.left || second.right <= first.left) return [a[0] + b[0], Math.max(a[1], b[1])];
      return undefined;
    }
    const surface = surfaces?.[0];
    return (surface && this.#reported.get(surface.index)) ?? surface?.resolution ?? PLATFORM_INPUTS[this.#platform ?? ""];
  }

  static inputKey(size: PlatformShader["inputSize"]): string {
    return size === "capture" ? size : size?.join("x") ?? "auto";
  }

  inputChoices(setting: PlatformShader) {
    const current = PlatformShaders.inputKey(setting.inputSize);
    const items = [
      { value: "auto", label: `Auto · ${this.automaticInputSize()?.join(" × ") ?? "Native"}` },
      { value: "capture", label: "Native" },
      ...INPUT_SIZES.map(value => ({ value, label: value.replace("x", " × ") })),
    ];
    if (!items.some(item => item.value === current)) items.push({ value: current, label: current.replace("x", " × ") });
    return [...items, { value: "custom", label: "Custom…" }];
  }

  async selectInput(value: string): Promise<PlatformShader> {
    if (value === "auto") return this.setInputSize(undefined);
    if (value === "capture") return this.setInputSize("capture");
    const match = /^(\d{1,4})\s*[x×, ]\s*(\d{1,4})$/i.exec(value.trim());
    const width = Number(match?.[1]), height = Number(match?.[2]);
    if (!(width > 0 && height > 0 && Math.max(width, height) <= 4096)) {
      throw new Error("Enter width x height between 1 and 4096 pixels.");
    }
    return this.setInputSize([width, height]);
  }

  async #probeSurface(launch: LaunchInstance, index: number, probe: number) {
    const active = () => this.#probe === probe && launch.state === "ready" && !this.#setting.inputSize;
    try {
      for (const delay of [0, 150, 350, 750, 1500, 2500]) {
        if (delay) await new Promise(resolve => setTimeout(resolve, delay));
        if (!active()) return;
        const size = await launch.surfaceResolution(index);
        if (size && active()) {
          this.#reported.set(index, size);
          return;
        }
      }
    } catch (error) {
      if (active()) console.warn("Could not read emulator resolution", error);
    }
  }

  readonly #refreshResolution = async () => {
    const launch = this.#launch;
    if (!launch || this.#setting.inputSize || launch.state !== "ready") return;
    const probe = ++this.#probe;
    const sources = launch.request.surfaces.filter(item => item.dynamicResolution && item.attach.preferredSize.width > 0);
    await Promise.all(sources.map(item => this.#probeSurface(launch, item.index, probe)));
    const setting = this.#setting;
    if (probe !== this.#probe || launch.state !== "ready" || !setting.enabled || !setting.preset || setting.inputSize) return;
    const size = this.automaticInputSize();
    if (size?.[0] === this.#appliedInput?.[0] && size?.[1] === this.#appliedInput?.[1]) return;
    await this.#attach(setting.preset, undefined).catch(error => console.error("Failed to resize shader", error));
  };

  /** Starts presenting `platform` on `target`, applying its saved shader. */
  async start(platform: string, target: () => ShaderTarget | undefined): Promise<PlatformShader> {
    this.stop();
    this.#platform = platform;
    this.#target = target;
    const version = this.#version;
    const setting = await this.setting(platform);
    if (version !== this.#version) return setting;
    this.#setting = setting;
    this.#launch = window.Polymer.emulator.activeLaunch ?? undefined;
    this.#launch?.addEventListener("surfacesChanged", this.#refreshResolution);
    this.#launch?.addEventListener("discchange", this.#refreshResolution);
    window.addEventListener("resize", this.#refreshResolution);
    if (setting.enabled && setting.preset) await this.#attach(setting.preset, setting.inputSize);
    void this.#refreshResolution();
    return setting;
  }

  stop(): void {
    this.#probe++;
    this.#launch?.removeEventListener("surfacesChanged", this.#refreshResolution);
    this.#launch?.removeEventListener("discchange", this.#refreshResolution);
    window.removeEventListener("resize", this.#refreshResolution);
    this.#launch = undefined;
    this.#setting = DEFAULT_SHADER;
    this.#detach();
    this.#reported.clear();
    this.#platform = undefined;
    this.#target = undefined;
  }

  /** Applies `entry` to the current game and saves it for its platform. */
  async apply(entry: ShaderPresetEntry): Promise<PlatformShader> {
    return this.#update({ preset: entry.relativePath, enabled: true });
  }

  async setEnabled(enabled: boolean): Promise<PlatformShader> {
    return this.#update({ enabled });
  }

  async setInputSize(inputSize: PlatformShader["inputSize"]): Promise<PlatformShader> {
    return this.#update({ inputSize });
  }

  async clear(): Promise<PlatformShader> {
    return this.#update({ preset: null, enabled: true });
  }

  async #update(change: Partial<PlatformShader>): Promise<PlatformShader> {
    const platform = this.#platform;
    if (!platform) return DEFAULT_SHADER;
    const settings = await PlatformShaders.#settings();
    if (platform !== this.#platform) return DEFAULT_SHADER;
    const setting = settings[platform] = { ...(settings[platform] ?? DEFAULT_SHADER), ...change };
    await localStorage.setItem(STORAGE_KEY, JSON.stringify(settings));
    if (platform !== this.#platform) return setting;
    this.#setting = setting;
    if (setting.enabled && setting.preset) await this.#attach(setting.preset, setting.inputSize);
    else this.#detach();
    void this.#refreshResolution();
    return setting;
  }

  async #attach(relativePath: string, size: PlatformShader["inputSize"]): Promise<void> {
    const version = ++this.#version;
    const entry = await window.Polymer.shaders.resolve(relativePath);
    if (!entry || version !== this.#version) return;
    const inputSize = size === "capture" ? undefined : size ?? this.automaticInputSize();
    const preset = await new ShaderPreset(entry.url, { inputSize }).ready;
    const target = this.#target?.();
    if (version !== this.#version || !target) return;
    try {
      this.#chain = target.attachShader(preset);
      this.#appliedInput = inputSize;
    } catch (error) {
      console.error("Failed to attach shader", error);
    }
  }

  #detach(): void {
    this.#version += 1;
    this.#chain?.detach();
    this.#chain = undefined;
    this.#appliedInput = undefined;
  }

  static async #settings(): Promise<Record<string, PlatformShader>> {
    try {
      return JSON.parse((await localStorage.getItem(STORAGE_KEY)) ?? "{}") ?? {};
    } catch {
      return {};
    }
  }
}
