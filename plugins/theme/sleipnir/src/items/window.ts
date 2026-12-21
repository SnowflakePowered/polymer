import { Color } from "../engine/color";
import { QObject } from "../engine/object";
import { Item } from "./item";

/** QtQuick.Window's `Screen` attached object, describing the shell's display. */
export class Screen extends QObject {
  static override readonly properties: typeof QObject.properties = {
    width: { type: "real" }, height: { type: "real" }, desktopAvailableWidth: { type: "real" }, desktopAvailableHeight: { type: "real" },
    devicePixelRatio: { type: "real", value: 1 }, pixelDensity: { type: "real", value: 96 / 25.4 }, name: { type: "string", value: "Polymer" },
    manufacturer: { type: "string" }, model: { type: "string" }, serialNumber: { type: "string" }, virtualX: { type: "real" }, virtualY: { type: "real" },
    orientation: { type: "int", value: 2 }, primaryOrientation: { type: "int", value: 2 },
  };
  private static instance: Screen | null = null;

  static attach() {
    return Screen.instance ??= new Screen();
  }

  static resize(width: number, height: number) {
    const ratio = window.devicePixelRatio || 1;
    Object.assign(Screen.attach(), { width, height, desktopAvailableWidth: width, desktopAvailableHeight: height, devicePixelRatio: ratio, pixelDensity: 96 / 25.4 * ratio });
  }
}
QObject.install(Screen);

/** The `Window` attached object: the size and root item of the theme's window. */
export class WindowAttached extends QObject {
  static override readonly properties: typeof QObject.properties = {
    width: { type: "real" }, height: { type: "real" }, window: { type: "var", value: null }, contentItem: { type: "var", value: null },
    active: { type: "bool", value: true }, activeFocusItem: { type: "var", value: null }, visibility: { type: "int", value: 5 },
  };
}
QObject.install(WindowAttached);

/** QtQuick.Window `Window`: drawn in place, since a theme only ever gets the shell's one window. */
export class Window extends Item {
  static override readonly properties: typeof QObject.properties = {
    visible: { type: "bool", value: false }, title: { type: "string" }, visibility: { type: "int", value: 2 }, color: { type: "color", value: "#ffffff" },
    screen: { type: "var", value: null }, flags: { type: "int" }, modality: { type: "int" }, active: { type: "bool" }, minimumWidth: { type: "int" },
    minimumHeight: { type: "int" }, maximumWidth: { type: "int" }, maximumHeight: { type: "int" },
  };
  static override readonly methods: typeof QObject.methods = ["show", "hide", "showFullScreen", "showMaximized", "showNormal", "close", "raise", "lower", "requestActivate"];
  static override readonly enums: typeof QObject.enums = { Hidden: 0, AutomaticVisibility: 1, Windowed: 2, Minimized: 3, Maximized: 4, FullScreen: 5 };
  private static attached: WindowAttached | null = null;

  static attach() {
    return Window.attached ??= new WindowAttached();
  }

  static resize(root: Item, width: number, height: number) {
    Object.assign(Window.attach(), { width, height, window: root, contentItem: root });
  }

  show() {
    this.visible = true;
  }

  showFullScreen() {
    this.show();
  }

  showMaximized() {
    this.show();
  }

  showNormal() {
    this.show();
  }

  hide() {
    this.visible = false;
  }

  close() {
    this.hide();
  }

  raise() {}

  lower() {}

  requestActivate() {}

  protected override paint() {
    super.paint();
    this.css("background-color", Color.css(this.property("color")!.get()));
  }
}
QObject.install(Window);

/** QtQuick's `GraphicsInfo` attached object; ShaderEffect runs GLSL ES 1.00 source, which Qt would call an OpenGL ES 2.0 scene graph. */
export class GraphicsInfo extends QObject {
  static override readonly properties: typeof QObject.properties = {
    api: { type: "int", value: 3 }, shaderType: { type: "int", value: 1 }, shaderCompilationType: { type: "int", value: 1 }, shaderSourceType: { type: "int", value: 1 },
    majorVersion: { type: "int", value: 2 }, minorVersion: { type: "int" }, profile: { type: "int" }, renderableType: { type: "int", value: 2 },
  };
  static override readonly enums: typeof QObject.enums = {
    Unknown: 0, Software: 1, OpenVG: 2, OpenGL: 3, Direct3D12: 4, Null: 5, OpenGLRhi: 6, Direct3D11Rhi: 7, VulkanRhi: 8, MetalRhi: 9, NullRhi: 10,
    UnknownShadingLanguage: 0, GLSL: 1, HLSL: 2, RhiShader: 3, RuntimeCompilation: 1, OfflineCompilation: 2, ShaderSourceString: 1, ShaderSourceFile: 2, ShaderByteCode: 4,
    OpenGLNoProfile: 0, OpenGLCoreProfile: 1, OpenGLCompatibilityProfile: 2, SurfaceFormatUnspecified: 0, SurfaceFormatOpenGL: 1, SurfaceFormatOpenGLES: 2,
  };
  private static instance: GraphicsInfo | null = null;

  static attach() {
    return GraphicsInfo.instance ??= new GraphicsInfo();
  }
}
QObject.install(GraphicsInfo);
