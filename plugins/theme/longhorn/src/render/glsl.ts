import { Color } from "@polymer-fe/theme-shell/color";
import type { GlslShader, GlslShaderModule } from "@polymer-fe/frontend/types/glsl";

type Program = { module: GlslShaderModule; uniforms: ReadonlyMap<string, string>; attributes: ReadonlySet<string> };

export type GlslFrame = {
  width: number;
  height: number;
  texture: readonly [number, number];
  screen: readonly [number, number];
  colors: readonly [number, number, number, number];
  saturation: number;
  cornerRadius: number;
  parameters: ReadonlyMap<string, string>;
};

const FRAGMENT = `#define FRAGMENT
highp vec4 polymer_straight(highp vec4 color) { return color.a > 0.0 ? vec4(color.rgb / color.a, color.a) : vec4(0.0); }
#define texture2D(sampler, uv) polymer_straight(texture2D(sampler, uv))
#define main polymer_main
`;

const EPILOGUE = `
#undef main
void main() { polymer_main(); gl_FragColor.rgb *= gl_FragColor.a; }
`;

const BUILTIN = {
  MVPMatrix: (frame: GlslFrame) => [2 / frame.width, 0, 0, 0, 0, -2 / frame.height, 0, 0, 0, 0, 1, 0, -1, 1, 0, 1],
  TextureSize: (frame: GlslFrame) => frame.texture,
  InputSize: (frame: GlslFrame) => frame.texture,
  OutputSize: (frame: GlslFrame) => [frame.width, frame.height],
  OutputOffset: () => [0, 0],
  Resolution: (frame: GlslFrame) => frame.screen,
  saturation: (frame: GlslFrame) => [frame.saturation],
  es_cornerRadius: (frame: GlslFrame) => [frame.cornerRadius],
  FrameCount: () => [0],
  FrameDirection: () => [1],
} satisfies Record<string, (frame: GlslFrame) => readonly number[]>;

const ALIASES: Readonly<Record<string, keyof typeof BUILTIN>> = {
  textureSize: "TextureSize", inputSize: "InputSize", outputSize: "OutputSize", outputOffset: "OutputOffset", resolution: "Resolution",
};

/** An EmulationStation GLSL shader drawn over an image through `attachShader`, with the uniforms and quad the ES renderer gives its custom shaders. */
export class GlslEffect {
  private static programs = new Map<string, Promise<Program | null>>();
  readonly image = document.createElement("img");
  private shader: GlslShader | null = null;
  private program: Program | null = null;
  private path = "";
  failed = false;

  constructor(host: HTMLElement, private readonly changed: () => void) {
    this.image.style.cssText = "position:absolute;left:0;top:0;width:100%;height:100%;pointer-events:none";
    host.appendChild(this.image);
  }

  get active() {
    return this.shader !== null;
  }

  private static load(url: string) {
    let program = GlslEffect.programs.get(url);
    if (program) return program;
    const sourceText = url === "identity" ? Promise.resolve(`
#ifdef VERTEX
attribute vec2 VertexCoord;
attribute vec2 TexCoord;
uniform mat4 MVPMatrix;
varying vec2 uv;
void main() { uv = TexCoord; gl_Position = MVPMatrix * vec4(VertexCoord, 0., 1.); }
#else
precision mediump float;
varying vec2 uv;
uniform sampler2D source;
void main() { gl_FragColor = texture2D(source, uv); }
#endif`) : fetch(url).then(response => {
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      return response.text();
    });
    program = sourceText.then(async source => {
      const version = source.match(/^\s*#version[^\n]*\n/)?.[0] ?? "";
      const body = source.slice(version.length);
      const module = window.Polymer.glsl.createShaderModule({ label: url, vertex: `${version}#define VERTEX\n${body}`, fragment: `${version}${FRAGMENT}${body}${EPILOGUE}` });
      const errors = (await module.getCompilationInfo()).messages.filter(message => message.type === "error");
      if (errors.length) {
        console.warn(`longhorn: ${url}: ${errors.map(message => message.message).join("\n")}`);
        return null;
      }
      const uniforms = new Map([...body.matchAll(/\buniform\s+(?:\w+\s+)*?(bool|int|float|vec[234]|mat4|sampler2D)\s+(\w+)\s*;/g)].map(([, type, name]) => [name, type]));
      const attributes = new Set([...body.matchAll(/\b(?:attribute|COMPAT_ATTRIBUTE)\s+(?:\w+\s+)*?(?:float|vec[234])\s+(\w+)\s*;/g)].map(([, name]) => name));
      return { module, uniforms, attributes };
    }).catch(error => {
      console.warn(`longhorn: ${url}: ${error}`);
      return null;
    });
    GlslEffect.programs.set(url, program);
    return program;
  }

  use(url: string) {
    if (url === this.path) return;
    this.path = url;
    this.shader?.detach();
    this.shader = this.program = null;
    this.failed = false;
    void GlslEffect.load(url).then(program => {
      if (this.path !== url) return;
      this.failed = !program;
      if (program) {
        this.program = program;
        this.shader = this.image.attachShader(program.module);
      }
      this.changed();
    });
  }

  draw(frame: GlslFrame, input?: HTMLElement) {
    const { shader, program } = this;
    if (!shader || !program) return;
    const { width, height } = frame;
    const attributes: [string[], number[], 2 | 4][] = [
      [["VertexCoord", "positionVertex"], [0, 0, width, 0, 0, height, width, height], 2],
      [["TexCoord", "texCoordVertex"], [0, 0, 1, 0, 0, 1, 1, 1], 2],
      [["COLOR", "colorVertex"], frame.colors.flatMap(GlslEffect.channels), 4],
    ];
    for (const [names, values, size] of attributes) {
      for (const name of names) if (program.attributes.has(name)) shader.setAttribute(name, values, size);
    }
    for (const [name, type] of program.uniforms) {
      const builtin = BUILTIN[(ALIASES[name] ?? name) as keyof typeof BUILTIN];
      if (type === "sampler2D" && input) shader.setSampler(name, input);
      else if (builtin) shader.setUniform(name, builtin(frame));
      else if (type !== "sampler2D") shader.setUniform(name, GlslEffect.parameter(type, frame.parameters.get(name)));
    }
  }

  private static parameter(type: string, value: string | undefined): number[] {
    const components = { vec2: 2, vec3: 3, vec4: 4, mat4: 16 }[type] ?? 1;
    if (value === undefined) return new Array<number>(components).fill(0);
    if (type === "bool") return [value === "true" || value === "1" ? 1 : 0];
    if (type !== "vec4") return value.trim().split(/\s+/).slice(0, components).map(Number.parseFloat).map(number => number || 0);
    const numeric = value === "0" || value === "1" || /[ .]/.test(value);
    if (!numeric) return GlslEffect.channels(Color.parse(value));
    if (value.includes(".00")) return GlslEffect.channels(Math.trunc(Number.parseFloat(value)) >>> 0);
    return [...value.trim().split(/\s+/).map(Number.parseFloat), 0, 0, 0, 0].slice(0, 4).map(number => number || 0);
  }

  private static channels(color: number) {
    return [color >>> 24, (color >>> 16) & 0xff, (color >>> 8) & 0xff, color & 0xff].map(channel => channel / 255);
  }

  dispose() {
    this.path = "";
    this.shader?.detach();
    this.image.remove();
  }
}

export class ShaderCapture {
  private static slots = new Set<number>();
  private slot = 0;
  readonly node = document.createElement("div");

  constructor() {
    while (ShaderCapture.slots.has(this.slot)) this.slot++;
    ShaderCapture.slots.add(this.slot);
    this.node.style.cssText = `position:absolute;overflow:hidden;pointer-events:none;top:-20000px;left:${-20000 - this.slot * 8192}px`;
    document.body.appendChild(this.node);
  }

  size(width: number, height: number) {
    this.node.style.width = `${width}px`;
    this.node.style.height = `${height}px`;
  }

  dispose() {
    this.node.remove();
    ShaderCapture.slots.delete(this.slot);
  }
}
