struct Viewport {
    size: vec2<f32>,
    radius: f32,
};

@group(0) @binding(0) var<uniform> viewport: Viewport;
@group(1) @binding(0) var source: texture_2d<f32>;
@group(1) @binding(1) var source_sampler: sampler;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) premultiply: f32,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) premultiply: f32,
};

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var output: VertexOutput;
    let w = input.position.z;
    let ndc = input.position.xy / viewport.size * vec2<f32>(2.0, -2.0) + vec2<f32>(-w, w);
    output.position = vec4<f32>(ndc, 0.0, w);
    output.uv = input.uv;
    output.color = input.color;
    output.premultiply = input.premultiply;
    return output;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    var texel = textureSample(source, source_sampler, input.uv);
    if input.premultiply > 1.5 {
        texel = vec4<f32>(texel.rgb, 1.0);
    } else if input.premultiply > 0.5 {
        texel = vec4<f32>(texel.rgb * texel.a, texel.a);
    }
    return texel * input.color;
}

@vertex
fn vs_mask(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(corner * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

@fragment
fn fs_mask(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let half = viewport.size * 0.5;
    let inset = abs(position.xy - half) - half + vec2<f32>(viewport.radius);
    let distance = length(max(inset, vec2<f32>(0.0))) - viewport.radius;
    return vec4<f32>(clamp(0.5 - distance, 0.0, 1.0));
}
