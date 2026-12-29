import type { FilterChain, ShaderPreset, ShaderPresetEntry } from "./polymer";
import type { Resolution } from "./types/emulator";

const STORAGE_KEY = "polymer.shaders";
const PLATFORM_INPUTS: Readonly<Partial<Record<string, Resolution>>> = {
  NINTENDO_GB: [160, 144],
  NINTENDO_GBC: [160, 144],
  NINTENDO_GBA: [240, 160],
  NINTENDO_NES: [256, 240],
  NINTENDO_SNES: [256, 224],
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
    return (await PlatformShaders.#settings())[platform] ?? DEFAULT_SHADER;
  }

  automaticInputSize(): Resolution | undefined {
    const surfaces = window.Polymer.emulator.activeLaunch?.request.surfaces;
    if (surfaces && surfaces.length > 1) return undefined;
    return surfaces?.[0]?.resolution ?? PLATFORM_INPUTS[this.#platform ?? ""];
  }

  /** Starts presenting `platform` on `target`, applying its saved shader. */
  async start(platform: string, target: () => ShaderTarget | undefined): Promise<PlatformShader> {
    this.#platform = platform;
    this.#target = target;
    const setting = await this.setting(platform);
    if (setting.enabled && setting.preset) await this.#attach(setting.preset, setting.inputSize);
    return setting;
  }

  stop(): void {
    this.#detach();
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
    if (setting.enabled && setting.preset) await this.#attach(setting.preset, setting.inputSize);
    else this.#detach();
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
    } catch (error) {
      console.error("Failed to attach shader", error);
    }
  }

  #detach(): void {
    this.#version += 1;
    this.#chain?.detach();
    this.#chain = undefined;
  }

  static async #settings(): Promise<Record<string, PlatformShader>> {
    try {
      return JSON.parse((await localStorage.getItem(STORAGE_KEY)) ?? "{}") ?? {};
    } catch {
      return {};
    }
  }
}
