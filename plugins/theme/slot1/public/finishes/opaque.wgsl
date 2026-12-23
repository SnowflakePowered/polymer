const METALLIC_SCALE: f32 = 0.212;
const SHEEN_INTENSITY: f32 = 0.4;
const SHEEN_FALLOFF: f32 = 4.0;

fn finish(input: FinishInput) -> Surface {
    var surface = sample_surface(input, input.uv);
    surface.metallic = clamp(surface.metallic * METALLIC_SCALE, 0.0, 1.0);
    let n_dot_v = clamp(dot(input.geometric, input.view), 0.0, 1.0);
    let sheen = pow(1.0 - n_dot_v, SHEEN_FALLOFF) * SHEEN_INTENSITY * (1.0 - surface.metallic);
    surface.base = vec4<f32>((material.color.rgb + sheen) * surface.occlusion, 1.0);
    return surface;
}
