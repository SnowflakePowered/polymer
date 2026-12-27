import type { MachineSpec } from "@polymer-fe/types";
import type { HTMLTrackedSurfaceElement, HTMLTrackedSurfaceGroupElement } from "./surfaces";
import type { FilterChain, ShaderPreset, ShaderPresetConstructor, ShadersApi } from "./shaders";
import type { SystemApi } from "./system";
import type { AndroidApi } from "./android";
import type { GlslApi, GlslShader, GlslShaderModule } from "./glsl";
import type { ControllersApi, InputApi } from "./controllers";
import type { EmulatorApi } from "./emulator";
import type { PluginApi } from "./plugins";
import type { ChromeApi } from "./chrome";
import type { CredentialsApi } from "./credentials";
import type { JobsApi } from "./jobs";
import type { ScrapingApi } from "./scraping";
import type { ConfigurationApi } from "./configuration";
import type { ConsoleStorageApi } from "./storage";
import type { LibraryApi } from "./library";

export type FilePickerOptions = {
  types?: readonly Readonly<{ description?: string; accept: Readonly<Record<string, string | readonly string[]>> }>[];
  excludeAcceptAllOption?: boolean;
  startIn?: FileSystemHandle;
};

declare global {
  interface Window {
    /** Window controls for themes that draw their own title bar. `close` closes a running game first, like the window's own close button. */
    minimize(): Promise<void>;
    toggleMaximize(): Promise<void>;
    /** Moves the window while the mouse button that is down stays pressed. */
    startDragging(): Promise<void>;
  }

  /** Rejects with an `AbortError` DOMException when the dialog is dismissed. */
  function showOpenFilePicker(options?: FilePickerOptions & { multiple?: boolean }): Promise<FileSystemFileHandle[]>;
  function showSaveFilePicker(options?: FilePickerOptions & { suggestedName?: string }): Promise<FileSystemFileHandle>;
  function showDirectoryPicker(options?: { startIn?: FileSystemHandle }): Promise<FileSystemDirectoryHandle>;

  interface Navigator {
    clearImageMipChains(): void;
  }

  interface HTMLVideoElement {
    /** Moves a loaded preset onto this video. A preset attaches once. */
    attachShader(preset: ShaderPreset): FilterChain;
    attachShader(module: GlslShaderModule): GlslShader;
  }

  interface HTMLImageElement {
    /** Moves a loaded preset onto this image. A preset attaches once. */
    attachShader(preset: ShaderPreset): FilterChain;
    attachShader(module: GlslShaderModule): GlslShader;
  }

  interface Window {
    readonly Polymer: Readonly<{
      /** UI-only host metadata; unavailable in plugin isolates. */
      readonly meta: Readonly<{ debug: boolean }>;
      readonly scraping: ScrapingApi;
      readonly configuration: ConfigurationApi;
      readonly consolestorage: ConsoleStorageApi;
      readonly emulator: EmulatorApi;
      readonly plugin: PluginApi;
      readonly input: InputApi;
      readonly controllers: ControllersApi;
      readonly library: LibraryApi;
      readonly jobs: JobsApi;
      readonly shaders: ShadersApi;
      readonly glsl: GlslApi;
      readonly credentials: CredentialsApi;
      readonly chrome: ChromeApi;
      readonly sys: SystemApi;
      readonly android?: AndroidApi;
      machine(id: string): MachineSpec | null;
    }>;
  }

  interface HTMLElementTagNameMap {
    "tracked-surface": HTMLTrackedSurfaceElement;
    "tracked-surface-group": HTMLTrackedSurfaceGroupElement;
  }

  var ShaderPreset: ShaderPresetConstructor;
  var FilterChain: { readonly prototype: FilterChain };
}
