export interface ShaderPresetOptions {
  inputSize?: readonly [number, number];
  /**
   * `content` renders over the composed surfaces; `element` over the whole box, for bezels.
   * `auto`, the default, measures which one the preset needs when it loads.
   */
  viewport?: "auto" | "content" | "element";
  /** The source's display aspect ratio. Inferred from the composed surfaces when omitted. */
  aspectRatio?: number;
}

export interface ShaderParameter {
  readonly id: string;
  readonly description: string;
  readonly initial: number;
  readonly minimum: number;
  readonly maximum: number;
  readonly step: number;
  readonly value: number;
}

/** A librashader preset loaded from a `file:` or `theme:` URL. */
export interface ShaderPreset {
  readonly ready: Promise<ShaderPreset>;
  readonly parameters: readonly ShaderParameter[];
  /** The viewport the preset renders into, once loaded. */
  readonly viewport: "content" | "element" | undefined;
}

export interface ShaderPresetConstructor {
  new (url: string | URL, options?: ShaderPresetOptions): ShaderPreset;
}

/** A preset found in the shader folder. */
export interface ShaderPresetEntry {
  readonly name: string;
  /** Folder of the preset inside the shader folder, with `/` separators. */
  readonly category: string;
  /** Path of the preset inside the shader folder, with `/` separators. */
  readonly relativePath: string;
  readonly url: string;
}

/** The `shaders_slang` folder in Polymer storage, read on every call. */
export interface ShadersApi {
  list(): Promise<ShaderPresetEntry[]>;
  /** Presets whose name and folder contain every whitespace-separated term. */
  search(query: string, options?: { limit?: number }): Promise<ShaderPresetEntry[]>;
  resolve(relativePath: string): Promise<ShaderPresetEntry | null>;
}

/** A preset attached to an element, rendering in the compositor. */
export interface FilterChain {
  /** Whether this preset is still the one attached to its element. */
  readonly attached: boolean;
  readonly parameters: readonly ShaderParameter[];
  getParameter(id: string): number | undefined;
  setParameter(id: string, value: number): void;
  /** The number of passes enabled, once set. */
  get passesEnabled(): number | undefined;
  set passesEnabled(count: number);
  detach(): void;
}
