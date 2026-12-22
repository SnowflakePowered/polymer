const TEXTURE_INFLUENCE: f32 = 0.2;
const METALLIC_SCALE: f32 = 0.98;
const METALLIC_IMPACT: f32 = 0.3;
const ROUGHNESS_SCALE: f32 = 0.372;
const NORMAL_DEPTH: f32 = 0.2;

fn sheen_ramp(u: f32) -> f32 {
    let x = fract(u);
    if (x < 0.284) {
        return mix(0.597, 1.0, x / 0.284);
    }
    if (x < 0.541) {
        return mix(1.0, 0.521, (x - 0.284) / 0.257);
    }
    if (x < 0.701) {
        return mix(0.521, 1.0, (x - 0.541) / 0.16);
    }
    return mix(1.0, 0.565, (x - 0.701) / 0.299);
}

fn finish(input: FinishInput) -> Surface {
    var surface = sample_surface(input, input.uv);
    let tint = material.color.rgb;
    let luma = dot(surface.base.rgb, vec3<f32>(0.299, 0.587, 0.114));
    surface.base = vec4<f32>(mix(tint, tint * luma, TEXTURE_INFLUENCE), 1.0);
    surface.metallic = clamp(METALLIC_SCALE * mix(1.0, surface.metallic, METALLIC_IMPACT), 0.0, 1.0);
    surface.roughness = clamp(ROUGHNESS_SCALE * sheen_ramp(input.uv.x), 0.0, 1.0);
    surface.normal = normalize(mix(input.geometric, surface.normal, NORMAL_DEPTH));
    return surface;
}
