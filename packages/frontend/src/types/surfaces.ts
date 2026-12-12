import type { FilterChain, ShaderPreset } from "./shaders";

export interface HTMLTrackedSurfaceElement extends HTMLElement {
  readonly preferredSize: Readonly<{ width: number; height: number }>;
  /** Moves a loaded preset onto this surface. A preset attaches once. */
  attachShader(preset: ShaderPreset): FilterChain;
  /**
   * Encodes the latest raw frame of the emulator surface, before shaders.
   * Rejects NotSupportedError for other types and InvalidStateError before the first frame.
   */
  captureSurface(type?: CaptureType): Promise<Uint8Array>;
}

export type CaptureType = "image/png" | "image/jpeg" | "image/webp";

export interface HTMLTrackedSurfaceGroupElement extends HTMLElement {
  /** Moves a loaded preset onto every surface stitched into this group. */
  attachShader(preset: ShaderPreset): FilterChain;
}
