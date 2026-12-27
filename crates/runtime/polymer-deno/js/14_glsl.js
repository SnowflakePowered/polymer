import { op_glsl_compile, op_glsl_drop } from "ext:core/ops";

const modules = new WeakMap();
const compiled = new FinalizationRegistry((id) => op_glsl_drop(id));

class GlslShaderModule {
  #compilation;

  constructor(descriptor) {
    this.label = String(descriptor.label ?? "");
    const compiling = "code" in descriptor
      ? op_glsl_compile(String(descriptor.code), null)
      : op_glsl_compile(String(descriptor.vertex), String(descriptor.fragment));
    modules.set(this, compiling.then(({ id }) => {
      if (id != null) compiled.register(this, id);
      return id;
    }));
    this.#compilation = compiling
      .then(({ messages }) => Object.freeze({ messages: Object.freeze(messages.map((message) => Object.freeze(message))) }));
    this.#compilation.catch(() => {});
  }

  getCompilationInfo() {
    return this.#compilation;
  }
}

/** The id of a compiled module once it has compiled, or null if it failed to. */
export function glslModuleId(module) {
  return modules.get(module);
}

export function createGlsl() {
  return Object.freeze({
    createShaderModule: (descriptor) => new GlslShaderModule(descriptor),
  });
}
