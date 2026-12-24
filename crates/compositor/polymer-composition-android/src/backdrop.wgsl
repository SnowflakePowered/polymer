struct Params {
    step: vec2<i32>,
    deviation: f32,
    premultiply: u32,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<uniform> params: Params;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
}

fn texel(position: vec2<i32>) -> vec4<f32> {
    let limit = vec2<i32>(textureDimensions(source)) - 1;
    let color = textureLoad(source, clamp(position, vec2<i32>(0), limit), 0);
    return select(color, vec4<f32>(color.rgb * color.a, color.a), params.premultiply != 0u);
}

@fragment
fn blur(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let center = vec2<i32>(position.xy);
    let deviation = max(params.deviation, 0.5);
    let reach = i32(ceil(deviation * 3.0));
    var total = vec4<f32>(0.0);
    var weight = 0.0;
    for (var offset = -reach; offset <= reach; offset++) {
        let factor = exp(-f32(offset * offset) / (2.0 * deviation * deviation));
        total += texel(center + params.step * offset) * factor;
        weight += factor;
    }
    return total / weight;
}
