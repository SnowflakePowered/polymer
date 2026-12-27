struct Frame {
    size: vec2u,
    standard: u32,
    range: u32,
    planes: array<vec4u, 3>,
    data: array<u32>,
}

@group(0) @binding(0) var<storage, read> frame: Frame;
@group(0) @binding(1) var result: texture_storage_2d<rgba8unorm, write>;

fn channel(plane: u32, p: vec2u) -> f32 {
    let info = frame.planes[plane];
    let offset = info.x - 64u + p.y * info.y + p.x * info.z;
    return f32((frame.data[offset >> 2u] >> ((offset & 3u) * 8u)) & 255u);
}

@compute @workgroup_size(8, 8)
fn convert(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(result);
    if any(id.xy >= size) { return; }
    let p = min(id.xy * frame.size / size, frame.size - 1u);
    let full = frame.range == 1u;
    let y = (channel(0u, p) - select(16.0, 0.0, full)) / select(219.0, 255.0, full);
    let uv = (vec2f(channel(1u, p / 2u), channel(2u, p / 2u)) - 128.0) / select(224.0, 255.0, full);
    let hd = frame.standard == 1u || (frame.standard == 0u && frame.size.y >= 720u);
    let weights = select(vec2f(0.299, 0.114), vec2f(0.2126, 0.0722), hd);
    let rb = y + 2.0 * (1.0 - weights) * uv.yx;
    let g = (y - dot(weights, rb)) / (1.0 - weights.x - weights.y);
    textureStore(result, id.xy, vec4f(rb.x, g, rb.y, 1.0));
}
