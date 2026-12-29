  const shaderPresets = new WeakMap();
  const unattachedPresets = new FinalizationRegistry((id) => ops.op_shader_preset_drop(id));

  class ShaderPreset {
    constructor(url, options = {}) {
      const href = new URL(String(url), globalThis.location.href).href;
      const loading = ops.op_shader_preset_load(href, {
        viewport: options.viewport ?? "auto",
        aspectRatio: options.aspectRatio,
        inputSize: options.inputSize == null ? undefined : [...options.inputSize],
      });
      this.ready = loading.then((loaded) => {
        shaderPresets.set(this, loaded);
        unattachedPresets.register(this, loaded.id, this);
        return this;
      });
      this.ready.catch(() => {});
    }

    get parameters() {
      return shaderPresets.get(this)?.parameters.map((parameter) => ({ ...parameter })) ?? [];
    }

    get viewport() {
      return shaderPresets.get(this)?.viewport;
    }
  }

  class FilterChain {
    #element;
    #attachment;
    #parameters;
    #passes;

    constructor(element, attachment, parameters) {
      this.#element = element;
      this.#attachment = attachment;
      this.#parameters = new Map(parameters.map((parameter) => [parameter.id, { ...parameter }]));
    }

    get attached() {
      return ops.op_shader_attached(this.#element.__id, this.#attachment);
    }

    get parameters() {
      return [...this.#parameters.values()].map((parameter) => ({ ...parameter }));
    }

    getParameter(id) {
      return this.#parameters.get(String(id))?.value;
    }

    setParameter(id, value) {
      const parameter = this.#parameters.get(String(id));
      if (!parameter) throw new RangeError(`unknown shader parameter ${id}`);
      parameter.value = Number(value);
      ops.op_shader_parameter(this.#element.__id, this.#attachment, parameter.id, parameter.value);
    }

    get passesEnabled() {
      return this.#passes;
    }

    set passesEnabled(count) {
      this.#passes = Math.max(0, Math.trunc(Number(count)));
      ops.op_shader_passes(this.#element.__id, this.#attachment, this.#passes);
    }

    detach() {
      ops.op_shader_detach(this.#element.__id, this.#attachment);
    }
  }

  class GlslShader {
    #element;
    #attachment = null;
    #detached = false;
    #uniforms = new Map();
    #attributes = new Map();
    #samplers = new Map();

    constructor(element, compiled) {
      this.#element = element;
      this.ready = compiled.then((id) => {
        if (id == null) throw new TypeError("the shader module failed to compile; see getCompilationInfo()");
        if (this.#detached) return this;
        this.#attachment = ops.op_glsl_attach(element.__id, id);
        for (const [name, values] of this.#uniforms) ops.op_glsl_uniform(element.__id, this.#attachment, name, values);
        for (const [name, [values, size]] of this.#attributes) {
          ops.op_glsl_attribute(element.__id, this.#attachment, name, values, size);
        }
        for (const [name, target] of this.#samplers) ops.op_glsl_sampler(element.__id, this.#attachment, name, target);
        return this;
      });
      this.ready.catch(() => {});
    }

    get attached() {
      return this.#attachment !== null && ops.op_shader_attached(this.#element.__id, this.#attachment);
    }

    setUniform(name, value) {
      const values = typeof value === "number" || typeof value === "boolean" ? [Number(value)] : Array.from(value, Number);
      this.#uniforms.set(String(name), values);
      if (this.#attachment !== null) ops.op_glsl_uniform(this.#element.__id, this.#attachment, String(name), values);
    }

    setAttribute(name, values, size) {
      const data = Array.from(values, Number);
      size = Math.min(4, Math.max(1, Math.trunc(Number(size))));
      this.#attributes.set(String(name), [data, size]);
      if (this.#attachment !== null) ops.op_glsl_attribute(this.#element.__id, this.#attachment, String(name), data, size);
    }

    setSampler(name, element) {
      if (element != null && !(element instanceof Element)) throw new TypeError("setSampler takes an element or null");
      const target = element?.__id ?? null;
      this.#samplers.set(String(name), target);
      if (this.#attachment !== null) ops.op_glsl_sampler(this.#element.__id, this.#attachment, String(name), target);
    }

    detach() {
      this.#detached = true;
      if (this.#attachment !== null) ops.op_shader_detach(this.#element.__id, this.#attachment);
    }
  }

  function attachShader(element, shader) {
    const compiled = globalThis.__polymerApi.glslModuleId(shader);
    if (compiled !== undefined) {
      if (!(element instanceof HTMLImageElement) && !(element instanceof HTMLVideoElement)) {
        throw new DOMException("GLSL shaders attach to <img> and <video>", "NotSupportedError");
      }
      return new GlslShader(element, compiled);
    }
    const preset = shader;
    const loaded = shaderPresets.get(preset);
    if (!loaded) throw new TypeError("ShaderPreset has not finished loading; await preset.ready");
    ops.op_shader_attach(element.__id, loaded.id);
    unattachedPresets.unregister(preset);
    return new FilterChain(element, loaded.id, loaded.parameters);
  }

  class HTMLTrackedSurfaceElement extends HTMLElement {
    get preferredSize() {
      return Object.freeze({
        width: Number(this.dataset.preferredWidth) || 0,
        height: Number(this.dataset.preferredHeight) || 0,
      });
    }

    attachShader(preset) {
      return attachShader(this, preset);
    }

    async captureSurface(type = "image/png") {
      if (type !== "image/png" && type !== "image/jpeg" && type !== "image/webp") {
        throw new DOMException(`${type} is not a supported capture type`, "NotSupportedError");
      }
      const bytes = await ops.op_surface_capture(this.__id, type);
      if (bytes == null) throw new DOMException("The surface has not presented a frame", "InvalidStateError");
      return bytes;
    }
  }

  class HTMLTrackedSurfaceGroupElement extends HTMLElement {
    attachShader(preset) {
      return attachShader(this, preset);
    }
  }

