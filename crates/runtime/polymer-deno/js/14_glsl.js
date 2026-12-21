import { op_glsl_compile } from "ext:core/ops";

class GlslShaderModule {
  #compilation;

  constructor(descriptor) {
    this.label = String(descriptor.label ?? "");
    this.#compilation = op_glsl_compile(String(descriptor.vertex), String(descriptor.fragment))
      .then((messages) => Object.freeze({ messages: Object.freeze(messages.map((message) => Object.freeze(message))) }));
    this.#compilation.catch(() => {});
  }

  getCompilationInfo() {
    return this.#compilation;
  }
}

export function createGlsl() {
  return Object.freeze({
    createShaderModule: (descriptor) => new GlslShaderModule(descriptor),
  });
}
