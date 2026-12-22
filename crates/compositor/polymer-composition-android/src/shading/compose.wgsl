struct Quad {
    destination: vec4<f32>,
    top: vec4<f32>,
    bottom: vec4<f32>,
    size: vec2<f32>,
    radius: f32,
    opacity: f32,
}

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) local: vec2<f32>,
}

var<immediate> quad: Quad;

@group(0) @binding(0) var screen: texture_2d<f32>;
@group(0) @binding(1) var bilinear: sampler;

@vertex
fn compose_vertex(@builtin(vertex_index) index: u32) -> Varyings {
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    var out: Varyings;
    out.position = vec4<f32>(
        mix(quad.destination.x, quad.destination.z, corner.x),
        mix(quad.destination.y, quad.destination.w, corner.y),
        0.0,
        1.0,
    );
    out.uv = mix(mix(quad.top.xy, quad.top.zw, corner.x), mix(quad.bottom.xy, quad.bottom.zw, corner.x), corner.y);
    out.local = corner * quad.size;
    return out;
}

@fragment
fn compose_fragment(input: Varyings) -> @location(0) vec4<f32> {
    let middle = quad.size * 0.5;
    let radius = min(quad.radius, min(middle.x, middle.y));
    let outside = abs(input.local - middle) - (middle - vec2<f32>(radius));
    let distance = length(max(outside, vec2<f32>(0.0))) - radius;
    let coverage = clamp(0.5 - distance, 0.0, 1.0);
    let color = textureSample(screen, bilinear, input.uv);
    return vec4<f32>(color.rgb, coverage * quad.opacity);
}
