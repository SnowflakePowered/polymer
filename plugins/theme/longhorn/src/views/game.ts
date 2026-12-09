import type { LaunchInstance, LaunchRequest } from "@polymer-fe/frontend";
import type { GameLauncher } from "@polymer-fe/frontend/launch";
import type { PlatformShaders, ShaderTarget } from "@polymer-fe/frontend/shaders";
import type { MenuStyle } from "../render/menu";

const DUAL_SCREEN = new Set(["NINTENDO_3DS", "NINTENDO_N3DS"]);

export type GameHost = Readonly<{
  launcher: GameLauncher;
  shaders: PlatformShaders;
  style: MenuStyle;
  started(instance: LaunchInstance): void;
  finished(error?: string): void;
}>;

/** The running game: one tracked surface per emulator output, or both 3DS screens stacked. */
export class GameView {
  readonly node = document.createElement("div");
  private surfaces = new Map<number, HTMLElement>();
  private target: HTMLElement | undefined;
  private loading = document.createElement("div");
  private unwatch = () => {};
  private cancelled = false;
  instance: LaunchInstance | null = null;

  constructor(private host: GameHost, parent: HTMLElement, title: string, readonly platform: string) {
    this.node.style.cssText = "position:absolute;inset:0;background:#000";
    if (DUAL_SCREEN.has(platform)) this.dualScreen();
    else this.target = this.surface(0, "position:absolute;inset:0;width:100%;height:100%;object-fit:contain");
    const { style } = host;
    this.loading.style.cssText = `position:absolute;inset:0;display:flex;align-items:center;justify-content:center;background:#000;${style.font(style.title)}`;
    this.loading.textContent = `LAUNCHING ${title.toUpperCase()}`;
    this.node.appendChild(this.loading);
    parent.appendChild(this.node);
  }

  private surface(index: number, css: string, container: HTMLElement = this.node) {
    const surface = document.createElement("tracked-surface");
    surface.setAttribute("src", String(index));
    surface.style.cssText = `display:block;background:transparent;${css}`;
    container.appendChild(surface);
    this.surfaces.set(index, surface);
    return surface;
  }

  private dualScreen() {
    const group = document.createElement("tracked-surface-group");
    group.style.cssText = "position:absolute;left:50%;top:0;height:100%;aspect-ratio:5/6;transform:translateX(-50%);display:grid;grid-template-rows:1fr 1fr";
    this.node.appendChild(group);
    this.surface(0, "width:100%;height:100%;object-fit:cover", group);
    this.surface(1, "width:80%;height:100%;justify-self:center;object-fit:cover", group);
    this.target = group;
  }

  async launch(request: LaunchRequest) {
    try {
      const instance = await this.host.launcher.start(request, index => this.surfaces.get(index), () => this.cancelled);
      if (instance) this.attach(instance);
    } catch (error) {
      this.host.finished(error instanceof Error ? error.message : String(error));
    }
  }

  attach(instance: LaunchInstance) {
    this.instance = instance;
    this.unwatch = this.host.launcher.watch(instance, {
      ready: () => {
        this.loading.remove();
        this.host.started(instance);
        const platform = instance.request.machine ?? this.platform;
        void this.host.shaders.start(platform, () => this.target as unknown as ShaderTarget | undefined).catch(error => console.warn("es: shader failed", error));
      },
      audio: () => {},
      surfaces: () => {},
      finished: error => {
        this.host.shaders.stop();
        this.host.finished(error);
      },
    });
  }

  dispose() {
    this.cancelled = true;
    this.unwatch();
    this.node.remove();
  }
}
