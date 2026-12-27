/** GLSL ES 1.00 (WebGL 1) sources, linked by name like a WebGL program. */
export interface GlslShaderModuleDescriptor {
  label?: string;
  vertex: string;
  fragment: string;
}

export interface GlslCompilationMessage {
  readonly message: string;
  readonly type: "error" | "warning" | "info";
  readonly stage: "vertex" | "fragment" | null;
  readonly lineNum: number;
  readonly linePos: number;
  readonly offset: number;
  readonly length: number;
}

export interface GlslCompilationInfo {
  readonly messages: readonly GlslCompilationMessage[];
}

/** Mirrors `GPUShaderModule`: creation never throws, errors arrive through `getCompilationInfo`. */
export interface GlslShaderModule {
  readonly label: string;
  getCompilationInfo(): Promise<GlslCompilationInfo>;
}

export interface GlslApi {
  createShaderModule(descriptor: GlslShaderModuleDescriptor | { label?: string; code: string }): GlslShaderModule;
}

/** A compiled module attached to an `<img>` or `<video>`, drawing the element's content as `sampler2D` inputs. */
export interface GlslShader {
  /** Resolves once the module compiled and was attached; rejects when it failed to compile. */
  readonly ready: Promise<GlslShader>;
  readonly attached: boolean;
  setUniform(name: string, value: number | boolean | ArrayLike<number>): void;
  /** Per-vertex values drawn as a triangle strip, `size` components each. */
  setAttribute(name: string, values: ArrayLike<number>, size: 1 | 2 | 3 | 4): void;
  /** Reads the sampler `name` from what `element` paints, or from this element's own content when `null`. */
  setSampler(name: string, element: Element | null): void;
  detach(): void;
}
