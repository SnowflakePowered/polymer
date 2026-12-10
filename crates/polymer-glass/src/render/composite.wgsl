struct Placement {
    glass_origin: vec2f,
    glass_scale: vec2f,
    chunk_origin: vec2f,
    chunk_size: vec2f,
}

@group(0) @binding(0) var<uniform> placement: Placement;
@group(0) @binding(1) var chunk: texture_storage_2d<rgba8unorm, read>;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(corner * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let texel = floor(placement.glass_origin + position.xy * placement.glass_scale - placement.chunk_origin);
    if any(texel < vec2f(0.0)) || any(texel >= placement.chunk_size) {
        discard;
    }
    let color = textureLoad(chunk, vec2i(texel));
    return vec4f(color.rgb * color.a, color.a);
}
