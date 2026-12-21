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
  createShaderModule(descriptor: GlslShaderModuleDescriptor): GlslShaderModule;
}
