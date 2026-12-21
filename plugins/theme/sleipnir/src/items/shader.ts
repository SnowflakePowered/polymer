import type { GlslShader } from "@polymer-fe/frontend/types/glsl";
import { Color } from "../engine/color";
import { QObject } from "../engine/object";
import { Cell, Effect } from "../engine/reactive";
import { Image } from "./image";
import { Item } from "./item";
import { ShaderEffectSource } from "./mirror";

const VERTEX = `uniform highp mat4 qt_Matrix;
attribute highp vec4 qt_Vertex;
attribute highp vec2 qt_MultiTexCoord0;
varying highp vec2 qt_TexCoord0;
void main() { qt_TexCoord0 = qt_MultiTexCoord0; gl_Position = qt_Matrix * qt_Vertex; }`;

const FRAGMENT = `varying highp vec2 qt_TexCoord0;
uniform sampler2D source;
uniform lowp float qt_Opacity;
void main() { gl_FragColor = texture2D(source, qt_TexCoord0) * qt_Opacity; }`;

const UNIFORM = /\buniform\s+(?:(?:lowp|mediump|highp)\s+)?(\w+)\s+(\w+)\s*;/g;

/** QtQuick `ShaderEffect`: runs its GLSL ES program over an `<img>` through `attachShader`, with the effect's properties as uniforms and the image behind its first image-backed sampler as the source. */
export class ShaderEffect extends Item {
  static override readonly properties: typeof QObject.properties = {
    vertexShader: { type: "string" }, fragmentShader: { type: "string" }, blending: { type: "bool", value: true }, cullMode: { type: "int" },
    mesh: { type: "var", value: null }, status: { type: "int", value: 1 }, log: { type: "string" }, supportsAtlasTextures: { type: "bool" },
  };
  static override readonly enums: typeof QObject.enums = { Compiled: 0, Uncompiled: 1, Error: 2, NoCulling: 0, BackFaceCulling: 1, FrontFaceCulling: 2 };
  private readonly surface = document.createElement("img");
  private shader: GlslShader | null = null;
  private layerHost: Item | null = null;
  private uniforms: [type: string, name: string][] = [];
  private readonly program = new Effect(() => {
    const vertex = this.property("vertexShader")!.get() as string || VERTEX, fragment = this.property("fragmentShader")!.get() as string || FRAGMENT;
    Cell.untracked(() => this.compile(vertex, fragment));
  }, "shader effect program");
  private readonly inputs = new Effect(() => this.update(), "shader effect inputs");

  constructor() {
    super();
    this.surface.style.cssText = "position:absolute;left:0;top:0;width:100%;height:100%;pointer-events:none";
    this.node.appendChild(this.surface);
  }

  attachLayer(host: Item | null) {
    this.layerHost = host;
    this.property("source")?.store(host);
    if (this.completed) this.program.evaluate();
  }

  layerPaint() {
    return {};
  }

  private compile(vertex: string, fragment: string) {
    this.shader?.detach();
    this.shader = null;
    this.property("status")!.store(1);
    this.uniforms = [...`${vertex}\n${fragment}`.matchAll(UNIFORM)].map(([, type, name]) => [type, name]);
    const module = window.Polymer.glsl.createShaderModule({ label: "ShaderEffect", vertex, fragment });
    const host = this.layerHost;
    const target = host instanceof Image ? host.node.querySelector<HTMLImageElement>(":scope > img") : host ? null : this.surface;
    if (!target) return;
    const shader = target.attachShader(module);
    this.shader = shader;
    this.inputs.evaluate();
    void module.getCompilationInfo().then(info => {
      if (this.shader !== shader) return;
      const errors = info.messages.filter(message => message.type === "error");
      this.property("log")!.store(info.messages.map(message => message.message).join("\n"));
      this.property("status")!.store(errors.length ? 2 : 0);
    });
  }

  private update() {
    const width = Math.max(1, this.property("width")!.get() as number), height = Math.max(1, this.property("height")!.get() as number);
    const uniforms = this.uniforms.map(([type, name]) => [type, name, this.property(name)?.get()] as const);
    const shader = this.shader;
    if (!shader) return;
    Cell.untracked(() => {
      shader.setAttribute("qt_Vertex", [0, 0, width, 0, 0, height, width, height], 2);
      shader.setAttribute("qt_MultiTexCoord0", [0, 0, 1, 0, 0, 1, 1, 1], 2);
      shader.setUniform("qt_Matrix", [2 / width, 0, 0, 0, 0, -2 / height, 0, 0, 0, 0, 1, 0, -1, 1, 0, 1]);
      shader.setUniform("qt_Opacity", 1);
      let source = "";
      for (const [type, name, value] of uniforms) {
        if (type === "sampler2D") source ||= this.sourceOf(value);
        else if (!name.startsWith("qt_")) this.send(shader, type, name, value);
      }
      if (this.layerHost) return;
      if (source) this.surface.setAttribute("src", source);
      else this.surface.removeAttribute("src");
    });
  }

  private sourceOf(value: unknown): string {
    const item = value instanceof ShaderEffectSource ? value.property("sourceItem")!.get() : value;
    return item instanceof Image ? item.property("source")!.get() as string : "";
  }

  private send(shader: GlslShader, type: string, name: string, value: unknown) {
    if (typeof value === "number" || typeof value === "boolean") return shader.setUniform(name, value);
    if (type.endsWith("vec4") && typeof value === "string") {
      const [r, g, b, a] = Color.parse(value);
      return shader.setUniform(name, [r / 255, g / 255, b / 255, a]);
    }
    if (!value || typeof value !== "object") return;
    const { x, y, z, w, width, height } = value as Record<string, number | undefined>;
    const values = [x, y, z, w, width, height].filter((part): part is number => typeof part === "number");
    if (values.length) shader.setUniform(name, values);
  }

  override componentComplete() {
    super.componentComplete();
    this.program.evaluate();
  }

  override destroy() {
    this.program.dispose();
    this.inputs.dispose();
    this.shader?.detach();
    super.destroy();
  }
}
QObject.install(ShaderEffect);
