export type GraphicsHook = "vulkan" | "d3d11" | "d3d12" | "opengl" | "metal";
export type Resolution = readonly [number, number];
export type EmulatorSurface = {
  index: number;
  resolution?: Resolution | (() => Resolution | undefined | Promise<Resolution | undefined>);
  pattern?: string;
  rotation?: number;
};

export type DepotType = "system" | "app" | "appcontent" | "appupdate";

export type UpdateCandidate = Readonly<{
  titleId: string;
  version: string;
  label: string;
  byteLength: number | null;
  source: unknown;
}>;

export type FirmwareDescription = Readonly<{
  platform: string;
  label: string;
  names: readonly string[];
  byteLength: number;
}>;
